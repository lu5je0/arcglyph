mod model;

use crate::config::{self, GroupCfg};
use crate::desktop::{self, Desktop};
use crate::gesture::GestureState;
use crate::i18n::{t, Lang, S};
use gpui::{
    canvas, div, fill, point, prelude::*, px, rgb, size, AnyElement, AnyWindowHandle, Bounds,
    Context, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, PathBuilder, Pixels, Point, SharedString, Subscription, Window, WindowBounds,
    WindowDecorations, WindowOptions,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState},
    menu::{ContextMenuExt, PopupMenuItem},
    switch::Switch,
    Icon, Sizable, Theme, ThemeMode, TitleBar,
};
use gpui_kit as gpui;
use gpui_kit::assets::IconName;
use gpui_kit::component as gpui_component;
use model::{Action, Model, Page};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};

static TRAY_CHANNEL: OnceLock<async_channel::Sender<ExternalMsg>> = OnceLock::new();

#[derive(Debug, Clone)]
pub enum ExternalMsg {
    Show,
    Quit,
}

pub fn send(message: ExternalMsg) {
    let _ = try_send(message);
}

pub fn try_send(message: ExternalMsg) -> bool {
    TRAY_CHANNEL
        .get()
        .is_some_and(|sender| sender.try_send(message).is_ok())
}

pub fn run() -> anyhow::Result<()> {
    let (sender, receiver) = async_channel::unbounded();
    let _ = TRAY_CHANNEL.set(sender);
    gpui_kit::application()
        .with_quit_mode(gpui::QuitMode::Explicit)
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Light, None, cx);
            Theme::update(cx, |theme| {
                theme.font_family = "Noto Sans CJK SC".into();
                theme.font_size = px(14.);
                theme.foreground = rgb(INK).into();
                theme.background = rgb(WHITE).into();
                theme.primary = rgb(PRIMARY).into();
                theme.button_primary = rgb(PRIMARY).into();
                theme.button_primary_hover = rgb(ACCENT).into();
                theme.button_primary_active = rgb(0x4938bd).into();
                theme.primary_hover = rgb(ACCENT).into();
                theme.primary_active = rgb(0x4938bd).into();
                theme.button = rgb(SOFT).into();
                theme.button_hover = rgb(SELECTED).into();
                theme.button_foreground = rgb(INK).into();
                theme.border = rgb(OUTLINE).into();
                theme.input = rgb(OUTLINE).into();
                theme.switch = rgb(0xc1c2cd).into();
                theme.switch_thumb = rgb(WHITE).into();
                theme.ring = rgb(PRIMARY).into();
                theme.radius = px(7.);
            });
            for path in ["ARCGLYPH_FONT", "ARCGLYPH_FONT_BOLD"]
                .into_iter()
                .filter_map(std::env::var_os)
            {
                if let Ok(bytes) = std::fs::read(path) {
                    let _ = cx.text_system().add_fonts(vec![bytes.into()]);
                }
            }
            let model = Rc::new(RefCell::new(Model::new(
                config::load_raw().unwrap_or_default(),
            )));
            cx.spawn(async move |cx| {
                let mut handle: Option<AnyWindowHandle> = None;
                while let Ok(message) = receiver.recv().await {
                    if matches!(message, ExternalMsg::Quit) {
                        cx.update(|cx| cx.quit());
                        break;
                    }
                    if let Some(existing) = handle {
                        if existing
                            .update(cx, |_, window, _| window.activate_window())
                            .is_ok()
                        {
                            continue;
                        }
                    }
                    {
                        let mut state = model.borrow_mut();
                        if !state.dirty {
                            if let Ok(cfg) = config::load_raw() {
                                state.cfg = cfg;
                                state.group =
                                    state.group.min(state.cfg.groups.len().saturating_sub(1));
                                let count = state
                                    .current_group()
                                    .map_or(0, |group| group.gestures.len());
                                let index = state.gesture.min(count.saturating_sub(1));
                                state.select_gesture(index);
                            }
                        }
                        state.drawing = false;
                        state.recording = false;
                    }
                    let model = model.clone();
                    let opening = cx.update(|cx| {
                        gpui_kit::open_window(
                            WindowOptions {
                                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                                    None,
                                    size(px(1120.), px(720.)),
                                    cx,
                                ))),
                                window_min_size: Some(size(px(820.), px(520.))),
                                app_id: Some("arcglyph".into()),
                                window_decorations: Some(WindowDecorations::Client),
                                ..Default::default()
                            },
                            cx,
                            move |window, cx| cx.new(|cx| Preferences::new(model, window, cx)),
                        )
                    });
                    match opening.await {
                        Ok((window, _view)) => handle = Some(window),
                        Err(error) => eprintln!("arcglyph preferences: {error:#}"),
                    }
                }
            })
            .detach();
        });
    Ok(())
}

const LOGO: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
    <path d="M6 23 14 9q1-2 2 0l5 9 5-7m-6 1 6-1 1 6" fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>
    <circle cx="6" cy="23" r="2.1" fill="white"/>
</svg>"##;

const WHITE: u32 = 0xffffff;
const INK: u32 = 0x1c1d24;
const SUB: u32 = 0x535666;
const MUTED: u32 = 0x6e7081;
const ACCENT: u32 = 0x5e4bda;
const TRACK: u32 = 0x7864ef;
const PRIMARY: u32 = 0x6955e9;
const BORDER: u32 = 0xe7e7ee;
const OUTLINE: u32 = 0xdcdde5;
const SOFT: u32 = 0xf7f7fb;
const SELECTED: u32 = 0xedeaff;
const SIDEBAR: u32 = 0xf5f5f8;
const PANEL: u32 = 0xfcfcfd;
const GRID: u32 = 0xf7f7fd;

#[derive(Clone, Copy)]
enum Field {
    Group,
    App,
    Keys,
    Label,
}

struct Preferences {
    model: Rc<RefCell<Model>>,
    group_input: Entity<InputState>,
    app_input: Entity<InputState>,
    keys_input: Entity<InputState>,
    label_input: Entity<InputState>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    toast: Option<String>,
    toast_generation: u64,
    picking: bool,
    pick_generation: u64,
    permissions: bool,
    fixing: bool,
    fixed: bool,
    login: bool,
    replay: Option<Instant>,
    editing_keys: bool,
    list_scroll: gpui::ScrollHandle,
    stroke: Vec<Point<Pixels>>,
    gesture_state: GestureState,
    drawing_bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Preferences {
    fn new(model: Rc<RefCell<Model>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let group_input = cx.new(|cx| InputState::new(window, cx));
        let app_input = cx.new(|cx| InputState::new(window, cx).placeholder("chrome, firefox…"));
        let keys_input = cx.new(|cx| InputState::new(window, cx).placeholder("LEFTCTRL + T"));
        let label_input = cx.new(|cx| InputState::new(window, cx));
        let mut subscriptions = vec![];
        for (field, input) in [
            (Field::Group, &group_input),
            (Field::App, &app_input),
            (Field::Keys, &keys_input),
            (Field::Label, &label_input),
        ] {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this, input, event, window, cx| match event {
                    InputEvent::Blur if matches!(field, Field::Keys) => {
                        this.editing_keys = false;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } if matches!(field, Field::Keys) => {
                        this.focus.focus(window, cx);
                    }
                    InputEvent::Change => this.edit(field, input.read(cx).value().to_string(), cx),
                    InputEvent::PressEnter { .. } if matches!(field, Field::App) => {
                        this.dispatch(Action::AttachApp, window, cx)
                    }
                    _ => {}
                },
            ));
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            model,
            group_input,
            app_input,
            keys_input,
            label_input,
            focus,
            _subscriptions: subscriptions,
            toast: None,
            toast_generation: 0,
            picking: false,
            pick_generation: 0,
            permissions: crate::perms::probe().ok(),
            fixing: false,
            fixed: false,
            login: crate::autostart::is_enabled(),
            replay: None,
            editing_keys: false,
            list_scroll: gpui::ScrollHandle::new(),
            stroke: vec![],
            gesture_state: GestureState::new(),
            drawing_bounds: Rc::new(Cell::new(Bounds::default())),
        };
        view.sync_inputs(window, cx);
        view
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.model.borrow();
        let values = [
            (
                &self.group_input,
                state
                    .current_group()
                    .map_or(String::new(), |group| group.name.clone()),
            ),
            (&self.app_input, state.app_input.clone()),
            (
                &self.keys_input,
                state
                    .current_gesture()
                    .map_or(String::new(), |gesture| gesture.keys.join(" + ")),
            ),
            (
                &self.label_input,
                state
                    .current_gesture()
                    .and_then(|gesture| gesture.label.clone())
                    .unwrap_or_default(),
            ),
        ];
        for (input, value) in values {
            if input.read(cx).value().as_str() != value {
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            }
        }
    }

    fn edit(&mut self, field: Field, value: String, cx: &mut Context<Self>) {
        let mut state = self.model.borrow_mut();
        let group_index = state.group;
        let changed = match field {
            Field::Group => state.cfg.groups.get_mut(group_index).is_some_and(|group| {
                if group.name == value {
                    return false;
                }
                group.name = value;
                true
            }),
            Field::App => {
                state.app_input = value;
                false
            }
            Field::Keys => state.current_gesture_mut().is_some_and(|gesture| {
                let keys = model::split_keys(&value);
                if gesture.keys == keys {
                    return false;
                }
                gesture.keys = keys;
                true
            }),
            Field::Label => state.current_gesture_mut().is_some_and(|gesture| {
                let label = (!value.is_empty()).then_some(value);
                if gesture.label == label {
                    return false;
                }
                gesture.label = label;
                true
            }),
        };
        state.dirty |= changed;
        cx.notify();
    }

    fn notify(&mut self, message: String, cx: &mut Context<Self>) {
        self.toast = Some(message);
        self.toast_generation += 1;
        let generation = self.toast_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2000))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.toast_generation == generation {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn dispatch(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let lang = self.model.borrow().lang();
        match &action {
            Action::Save => {
                let result = config::save(&self.model.borrow().cfg);
                let message = match result {
                    Ok(()) => {
                        self.model.borrow_mut().dirty = false;
                        t(lang, S::Saved).into()
                    }
                    Err(error) => format!("{}{error:#}", t(lang, S::SaveFailedPrefix)),
                };
                self.notify(message, cx);
            }
            Action::ToggleLogin => {
                let enabled = !self.login;
                match crate::autostart::set(enabled) {
                    Ok(()) => {
                        self.login = enabled;
                        self.notify(
                            t(
                                lang,
                                if enabled {
                                    S::AutostartOn
                                } else {
                                    S::AutostartOff
                                },
                            )
                            .into(),
                            cx,
                        );
                    }
                    Err(error) => {
                        self.notify(format!("{}{error:#}", t(lang, S::SaveFailedPrefix)), cx)
                    }
                }
            }
            Action::Pick => {
                self.pick(window, cx);
                return;
            }
            Action::FixPermissions => {
                self.fix_permissions(window, cx);
                return;
            }
            Action::Quit => {
                cx.quit();
                return;
            }
            _ => {}
        }
        if matches!(
            action,
            Action::AddGroup
                | Action::SelectGroup(_)
                | Action::Settings
                | Action::ManageGroup
                | Action::RemoveGroup(_)
                | Action::CopyGroup(_)
        ) {
            self.pick_generation += 1;
            self.picking = false;
        }
        if matches!(action, Action::Draw) {
            self.stroke.clear();
            self.gesture_state = GestureState::new();
        }
        self.replay = None;
        if self.editing_keys {
            self.editing_keys = false;
            self.focus.focus(window, cx);
        }
        let reveal = matches!(
            action,
            Action::AddGesture | Action::SelectGroup(_) | Action::RemoveGesture
        );
        self.model.borrow_mut().apply(action);
        if reveal {
            self.list_scroll.scroll_to_item(self.model.borrow().gesture);
        }
        self.sync_inputs(window, cx);
        cx.notify();
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        self.picking = true;
        self.pick_generation += 1;
        let generation = self.pick_generation;
        let group_index = self.model.borrow().group;
        let (sender, receiver) = async_channel::bounded(1);
        let gnome = desktop::detect() == Desktop::Gnome;
        if !gnome {
            window.minimize_window();
        }
        std::thread::spawn(move || {
            let result = if gnome {
                crate::gnome::Helper::connect().and_then(|helper| helper.pick_app())
            } else {
                std::thread::sleep(Duration::from_millis(1500));
                crate::focus::query().map(|(app, _, _)| (!app.is_empty()).then_some(app))
            };
            let _ = sender.send_blocking(result.map_err(|error| format!("{error:#}")));
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = receiver.recv().await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if this.pick_generation != generation {
                    return;
                }
                this.picking = false;
                let lang = this.model.borrow().lang();
                let message = match result {
                    Ok(Some(app)) => {
                        let mut model = this.model.borrow_mut();
                        if let Some(group) = model.cfg.groups.get_mut(group_index) {
                            if !group.apps.contains(&app) {
                                group.apps.push(app.clone());
                                model.dirty = true;
                            }
                        }
                        format!("{}{}", t(lang, S::AddedPrefix), app)
                    }
                    Ok(None) => t(lang, S::NoAppDetected).into(),
                    Err(error) => {
                        eprintln!("arcglyph window picker: {error}");
                        t(lang, S::PickWindowFailed).into()
                    }
                };
                window.activate_window();
                this.notify(message, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn fix_permissions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fixing {
            return;
        }
        self.fixing = true;
        let (sender, receiver) = async_channel::bounded(1);
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                use anyhow::Context;
                let output = std::process::Command::new("id").arg("-un").output()?;
                let user = String::from_utf8_lossy(&output.stdout).trim().to_string();
                anyhow::ensure!(!user.is_empty(), "could not determine current username");
                let output = std::process::Command::new("pkexec")
                    .args(["usermod", "-aG", "input", &user])
                    .output()
                    .context("cannot start pkexec")?;
                anyhow::ensure!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                Ok(())
            })();
            let _ = sender.send_blocking(result.map_err(|error| format!("{error:#}")));
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = receiver.recv().await else {
                return;
            };
            let _ = this.update_in(cx, |this, _, cx| {
                this.fixing = false;
                let lang = this.model.borrow().lang();
                let message = match result {
                    Ok(()) => {
                        this.fixed = true;
                        t(lang, S::PermFixDone).into()
                    }
                    Err(error) => format!("{}{error}", t(lang, S::PermFixFailedPrefix)),
                };
                this.notify(message, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let recording = self.model.borrow().recording;
        let key = event.keystroke.key.as_str();
        if key == "escape" {
            self.dispatch(Action::Cancel, window, cx);
            cx.stop_propagation();
        } else if recording {
            cx.stop_propagation();
            window.prevent_default();
            if let Some(main) = evdev_key(key) {
                let mods = &event.keystroke.modifiers;
                let mut keys = vec![];
                for (pressed, name) in [
                    (mods.control, "LEFTCTRL"),
                    (mods.shift, "LEFTSHIFT"),
                    (mods.alt, "LEFTALT"),
                    (mods.platform, "LEFTMETA"),
                ] {
                    if pressed {
                        keys.push(name.to_string());
                    }
                }
                keys.push(main);
                {
                    let mut state = self.model.borrow_mut();
                    if let Some(gesture) = state.current_gesture_mut() {
                        gesture.keys = keys;
                        state.dirty = true;
                    }
                    state.recording = false;
                }
                self.sync_inputs(window, cx);
                cx.notify();
            }
        } else if event.keystroke.modifiers.control && key == "s" {
            self.dispatch(Action::Save, window, cx);
            cx.stop_propagation();
            window.prevent_default();
        }
    }

    fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        action: Action,
        primary: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        Button::new(id.into())
            .label(label.into())
            .h(px(35.))
            .px(px(12.))
            .rounded(px(7.))
            .text_size(px(13.))
            .when(primary, |button| button.primary())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.dispatch(action.clone(), window, cx);
            }))
            .into_any_element()
    }

    fn toggle(
        &self,
        id: &'static str,
        title: &'static str,
        detail: &'static str,
        enabled: bool,
        action: Action,
        cx: &Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(MUTED))
                            .child(detail),
                    ),
            )
            .child(
                Switch::new(id)
                    .color(rgb(TRACK))
                    .checked(enabled)
                    .accessibility_label(title)
                    .on_change(cx.listener(move |this, _, window, cx| {
                        this.dispatch(action.clone(), window, cx)
                    })),
            )
            .into_any_element()
    }

    fn sidebar(&self, state: &Model, compact: bool, cx: &Context<Self>) -> AnyElement {
        let lang = state.lang();
        let mut groups = div()
            .id("group-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(4.));
        for (index, group) in state.cfg.groups.iter().enumerate() {
            let selected = state.page == Page::Groups && state.group == index;
            let owner = cx.entity().downgrade();
            let item = nav_item(selected)
                .id(("group", index))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.dispatch(Action::SelectGroup(index), window, cx)
                }))
                .child(icon(group_icon(group), 18.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(group.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .when(!group.enabled, |d| d.text_color(rgb(MUTED)))
                        .child(if group.enabled {
                            group.gestures.len().to_string()
                        } else {
                            "Ⅱ".into()
                        }),
                )
                .context_menu(move |menu, _, _| {
                    let copy = owner.clone();
                    let remove = owner.clone();
                    menu.item(PopupMenuItem::new(t(lang, S::CopyGroup)).on_click(
                        move |_, window, cx| {
                            let _ = copy.update(cx, |this, cx| {
                                this.dispatch(Action::CopyGroup(index), window, cx)
                            });
                        },
                    ))
                    .separator()
                    .item(
                        PopupMenuItem::new(t(lang, S::DeleteGroup)).on_click(
                            move |_, window, cx| {
                                let _ = remove.update(cx, |this, cx| {
                                    this.dispatch(Action::RemoveGroup(index), window, cx)
                                });
                            },
                        ),
                    )
                });
            groups = groups.child(item);
        }
        let settings = state.page == Page::Settings;
        div()
            .w(px(if compact { 172. } else { 202. }))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(BORDER))
            .px(px(12.))
            .pt(px(22.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                row()
                    .pl(px(12.))
                    .pr(px(6.))
                    .justify_between()
                    .child(caption(t(lang, S::GestureGroups)))
                    .child(
                        Button::new("add-group")
                            .ghost()
                            .icon(icon(IconName::Plus, 18.))
                            .tooltip(t(lang, S::AddGroup))
                            .accessibility_label(t(lang, S::AddGroup))
                            .size(px(30.))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dispatch(Action::AddGroup, window, cx)
                            })),
                    ),
            )
            .child(groups)
            .child(divider())
            .child(
                nav_item(settings)
                    .id("nav-settings")
                    .child(icon(IconName::Settings, 18.))
                    .child(t(lang, S::AppSettings))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.dispatch(
                            if settings {
                                Action::Groups
                            } else {
                                Action::Settings
                            },
                            window,
                            cx,
                        )
                    })),
            )
            .into_any_element()
    }

    fn group_page(&self, state: &Model, compact: bool, cx: &Context<Self>) -> AnyElement {
        let lang = state.lang();
        let Some(group) = state.current_group() else {
            return div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(16.))
                .items_center()
                .justify_center()
                .text_color(rgb(MUTED))
                .child(t(lang, S::SelectOrAddGroup))
                .child(self.button(
                    "new-group",
                    t(lang, S::AddGroup),
                    Action::AddGroup,
                    true,
                    cx,
                ))
                .into_any_element();
        };
        if state.managing {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .p(px(26.))
                .gap(px(20.))
                .child(
                    row()
                        .justify_between()
                        .child(heading(t(lang, S::GestureGroups)))
                        .child(self.button(
                            "done",
                            t(lang, S::Done),
                            Action::ManageGroup,
                            true,
                            cx,
                        )),
                )
                .child(self.group_editor(state, group, cx))
                .into_any_element();
        }
        let apps = if group.apps.is_empty() {
            t(lang, S::AppliesAll).to_owned()
        } else {
            group
                .apps
                .iter()
                .map(|app| match app.as_str() {
                    "google-chrome" => "Chrome",
                    "chromium" => "Chromium",
                    "microsoft-edge" => "Edge",
                    "firefox" => "Firefox",
                    other => other,
                })
                .collect::<Vec<_>>()
                .join("  ·  ")
        };
        let header = row()
            .h(px(if compact { 88. } else { 108. }))
            .flex_shrink_0()
            .px(px(if compact { 2. } else { 6. }))
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .child(
                        row().gap(px(14.)).child(heading(group.name.clone())).child(
                            Switch::new("enable-group")
                                .small()
                                .color(rgb(TRACK))
                                .checked(group.enabled)
                                .accessibility_label(t(lang, S::EnableGroup))
                                .on_change(cx.listener(|this, _, window, cx| {
                                    this.dispatch(Action::ToggleGroup, window, cx)
                                })),
                        ),
                    )
                    .child(
                        row()
                            .id("manage-group")
                            .gap(px(7.))
                            .text_size(px(13.))
                            .cursor_pointer()
                            .text_color(rgb(MUTED))
                            .hover(|s| s.text_color(rgb(ACCENT)))
                            .child(icon(IconName::Link, 14.))
                            .child(div().min_w_0().truncate().child(apps))
                            .child(icon(IconName::ChevronRight, 14.))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.dispatch(Action::ManageGroup, window, cx)
                            })),
                    ),
            )
            .child(
                Button::new("add-gesture")
                    .icon(icon(IconName::Plus, 16.))
                    .label(t(lang, S::AddGesture))
                    .h(px(35.))
                    .text_size(px(13.))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch(Action::AddGesture, window, cx)
                    })),
            );
        let list = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .px(px(if compact { 10. } else { 18. }))
            .child(header)
            .child(self.gesture_list(state, group, compact, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(list)
            .when(state.current_gesture().is_some(), |d| {
                d.child(self.inspector(state, compact, cx))
            })
            .into_any_element()
    }

    fn group_editor(&self, state: &Model, group: &GroupCfg, cx: &Context<Self>) -> AnyElement {
        let lang = state.lang();
        let chips = group.apps.iter().enumerate().map(|(index, app)| {
            let app = app.clone();
            div()
                .id(("app-chip", index))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(9.))
                .py(px(5.))
                .bg(rgb(SELECTED))
                .text_color(rgb(ACCENT))
                .rounded(px(6.))
                .child(app.clone())
                .child(
                    div()
                        .id(("detach", index))
                        .cursor_pointer()
                        .text_color(rgb(MUTED))
                        .child("×")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.dispatch(Action::DetachApp(app.clone()), window, cx)
                        })),
                )
        });
        div()
            .id("group-editor-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                card()
                    .p(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(15.))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(7.))
                                    .child(caption(t(lang, S::GroupName)))
                                    .child(Input::new(&self.group_input).large()),
                            )
                            .child(self.button(
                                "copy-group",
                                t(lang, S::CopyGroup),
                                Action::CopyGroup(state.group),
                                false,
                                cx,
                            )),
                    )
                    .child(caption(t(lang, S::AssociatedApps)))
                    .child(div().flex().flex_wrap().gap(px(7.)).children(chips))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Input::new(&self.app_input).large()),
                            )
                            .child(self.button(
                                "attach-app",
                                t(lang, S::Add),
                                Action::AttachApp,
                                false,
                                cx,
                            ))
                            .child(self.button(
                                "pick-app",
                                t(
                                    lang,
                                    if self.picking {
                                        S::ClickTargetWindow
                                    } else {
                                        S::PickWindow
                                    },
                                ),
                                Action::Pick,
                                false,
                                cx,
                            )),
                    ),
            )
            .into_any_element()
    }

    fn gesture_list(
        &self,
        state: &Model,
        group: &GroupCfg,
        compact: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let lang = state.lang();
        let pattern_width = px(if compact { 54. } else { 76. });
        let keys_width = px(if compact { 116. } else { 150. });
        let toggle_width = px(if compact { 44. } else { 50. });
        let padding = px(if compact { 6. } else { 14. });
        let header = row()
            .h(px(36.))
            .flex_shrink_0()
            .px(padding)
            .mb(px(3.))
            .border_b_1()
            .border_color(rgb(BORDER))
            .text_size(px(12.))
            .text_color(rgb(MUTED))
            .child(div().w(pattern_width).child(t(lang, S::Gestures)))
            .child(div().flex_1().child(t(lang, S::Action)))
            .child(div().w(keys_width).child(t(lang, S::Shortcut)))
            .child(
                div()
                    .w(toggle_width)
                    .text_center()
                    .child(t(lang, S::Enabled)),
            );
        let mut rows = div()
            .id("gesture-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .flex()
            .flex_col();
        for (index, gesture) in group.gestures.iter().enumerate() {
            let selected = state.gesture == index;
            let label = gesture
                .label
                .clone()
                .unwrap_or_else(|| t(lang, S::Unnamed).into());
            let points = pattern_points(&gesture.pattern);
            let color = if selected { ACCENT } else { SUB };
            let thumbnail = canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_gesture(bounds, &points, Trace::Mini(color), window)
                },
            )
            .w(px(34.))
            .h(px(26.));
            let content = row()
                .id(("select-gesture", index))
                .h_full()
                .flex_1()
                .min_w_0()
                .when(!gesture.enabled, |d| d.opacity(0.55))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.dispatch(Action::SelectGesture(index), window, cx)
                }))
                .child(div().w(pattern_width).flex_shrink_0().child(thumbnail))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .pr(px(6.))
                        .child(label.clone()),
                )
                .child(
                    keycaps(&gesture.keys, selected)
                        .w(keys_width)
                        .flex_shrink_0(),
                );
            let toggle = Switch::new(("toggle-gesture", index))
                .small()
                .color(rgb(TRACK))
                .accessibility_label(format!("{} · {}", t(lang, S::EnableGesture), label))
                .checked(gesture.enabled)
                .on_change(cx.listener(move |this, _, window, cx| {
                    this.dispatch(Action::ToggleGesture(index), window, cx)
                }));
            rows = rows.child(
                row()
                    .h(px(if compact { 46. } else { 54. }))
                    .flex_shrink_0()
                    .px(padding)
                    .border_1()
                    .border_color(rgb(WHITE))
                    .when(selected, |d| {
                        d.bg(rgb(SELECTED))
                            .rounded(px(9.))
                            .border_color(rgb(0xd9d3ff))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(ACCENT))
                    })
                    .when(!selected, |d| d.hover(|s| s.bg(rgb(SOFT))))
                    .when(!selected && state.gesture != index + 1, |d| {
                        d.border_0().border_b_1().border_color(rgb(BORDER))
                    })
                    .child(content)
                    .child(row().w(toggle_width).justify_center().child(toggle)),
            );
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(rows)
            .into_any_element()
    }

    fn inspector(&self, state: &Model, compact: bool, cx: &Context<Self>) -> AnyElement {
        let lang = state.lang();
        let gesture = state.current_gesture().unwrap();
        let preview =
            if state.drawing {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(caption(t(lang, S::DrawPatternHint)))
                    .child(self.gesture_canvas(&gesture.pattern, true, cx))
                    .child(self.button(
                        "cancel-drawing",
                        t(lang, S::Cancel),
                        Action::Cancel,
                        false,
                        cx,
                    ))
                    .into_any_element()
            } else {
                let mut editor = div()
                    .flex()
                    .flex_col()
                    .gap(px(9.))
                    .child(self.gesture_canvas(&gesture.pattern, false, cx))
                    .child(
                        row()
                            .gap(px(10.))
                            .child(
                                Button::new("draw-gesture")
                                    .flex_1()
                                    .icon(icon(IconName::Pencil, 16.))
                                    .label(t(
                                        lang,
                                        if gesture.pattern.is_empty() {
                                            S::DrawPattern
                                        } else {
                                            S::Redraw
                                        },
                                    ))
                                    .h(px(35.))
                                    .text_size(px(13.))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dispatch(Action::Draw, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("edit-directions")
                                    .flex_1()
                                    .icon(icon(IconName::Compass, 16.))
                                    .label(t(
                                        lang,
                                        if state.directions {
                                            S::Done
                                        } else {
                                            S::DragDirection
                                        },
                                    ))
                                    .h(px(35.))
                                    .text_size(px(13.))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.dispatch(Action::Directions, window, cx)
                                    })),
                            ),
                    );
                if state.directions {
                    let mut pad = div().flex().flex_col().gap(px(4.));
                    for directions in [['7', '8', '9'], ['4', ' ', '6'], ['1', '2', '3']] {
                        pad = pad.child(div().flex().gap(px(4.)).children(
                            directions.into_iter().map(|direction| {
                                if direction == ' ' {
                                    div().size(px(30.)).into_any_element()
                                } else {
                                    Button::new(SharedString::from(format!(
                                        "direction-{direction}"
                                    )))
                                    .label(arrow(direction).to_string())
                                    .h(px(30.))
                                    .w(px(30.))
                                    .p_0()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.dispatch(
                                            Action::AppendDirection(direction),
                                            window,
                                            cx,
                                        );
                                    }))
                                    .into_any_element()
                                }
                            }),
                        ));
                    }
                    editor = editor.child(
                        div().flex().items_center().gap(px(8.)).child(pad).child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(5.))
                                .child(self.button(
                                    "backspace-pattern",
                                    t(lang, S::Delete),
                                    Action::BackspaceDirection,
                                    false,
                                    cx,
                                ))
                                .child(self.button(
                                    "clear-pattern",
                                    t(lang, S::Clear),
                                    Action::ClearPattern,
                                    false,
                                    cx,
                                )),
                        ),
                    );
                }
                editor.into_any_element()
            };
        let shortcut = if self.editing_keys {
            Input::new(&self.keys_input)
                .appearance(false)
                .w_full()
                .into_any_element()
        } else {
            row()
                .id("edit-keys")
                .cursor_text()
                .h_full()
                .w_full()
                .child(keycaps(&gesture.keys, false))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.editing_keys = true;
                    this.keys_input.read(cx).focus_handle(cx).focus(window, cx);
                    cx.notify();
                }))
                .into_any_element()
        };
        let record = Button::new("record-keys")
            .ghost()
            .compact()
            .label(t(
                lang,
                if state.recording {
                    S::PressKeys
                } else {
                    S::Record
                },
            ))
            .text_color(rgb(ACCENT))
            .text_size(px(12.))
            .on_click(cx.listener(|this, _, window, cx| this.dispatch(Action::Record, window, cx)));
        let title = row()
            .justify_between()
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(lang, S::GestureDetails)),
            )
            .when(!state.drawing && !gesture.pattern.is_empty(), |d| {
                d.child(
                    Button::new("replay")
                        .ghost()
                        .size(px(30.))
                        .icon(icon(IconName::Play, 16.))
                        .tooltip(t(lang, S::Replay))
                        .accessibility_label(t(lang, S::Replay))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.replay = Some(Instant::now());
                            cx.notify();
                        })),
                )
            });
        div()
            .id("inspector-scroll")
            .w(px(if compact { 280. } else { 334. }))
            .flex_shrink_0()
            .h_full()
            .border_l_1()
            .border_color(rgb(BORDER))
            .bg(rgb(PANEL))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(19.))
                    .py(px(25.))
                    .px(px(if compact { 14. } else { 22. }))
                    .child(title)
                    .child(preview)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .mt(px(5.))
                            .child(field_label(t(lang, S::Description)))
                            .child(Input::new(&self.label_input).large().text_size(px(14.))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(field_label(t(lang, S::Shortcut)))
                            .child(
                                row()
                                    .h(px(40.))
                                    .pl(px(10.))
                                    .pr(px(4.))
                                    .bg(rgb(WHITE))
                                    .border_1()
                                    .border_color(rgb(if state.recording || self.editing_keys {
                                        PRIMARY
                                    } else {
                                        OUTLINE
                                    }))
                                    .rounded(px(7.))
                                    .child(div().flex_1().min_w_0().h_full().child(shortcut))
                                    .child(record),
                            ),
                    )
                    .child(divider().mt(px(6.)))
                    .child(
                        row().child(
                            Button::new("remove-gesture")
                                .ghost()
                                .compact()
                                .icon(icon(IconName::Trash, 16.))
                                .text_color(rgb(MUTED))
                                .label(t(lang, S::RemoveGesture))
                                .text_size(px(13.))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.dispatch(Action::RemoveGesture, window, cx)
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn settings(&self, state: &Model, cx: &Context<Self>) -> AnyElement {
        let lang = state.lang();
        let login = if crate::autostart::is_managed() {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(t(lang, S::LaunchAtLogin))
                .child(caption(t(lang, S::LoginManaged)))
                .into_any_element()
        } else {
            self.toggle(
                "login-toggle",
                t(lang, S::LaunchAtLogin),
                t(lang, S::LoginScope),
                self.login,
                Action::ToggleLogin,
                cx,
            )
        };
        div()
            .id("settings-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .p(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        row()
                            .justify_between()
                            .child(heading(t(lang, S::AppSettings)))
                            .child(caption(format!("ArcGlyph v{}", env!("CARGO_PKG_VERSION")))),
                    )
                    .child(
                        card()
                            .px(px(18.))
                            .py(px(13.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(section(t(lang, S::GestureRecognition)))
                            .child(self.toggle(
                                "global-toggle",
                                t(lang, S::GlobalSwitch),
                                t(lang, S::GlobalScope),
                                state.cfg.enabled,
                                Action::ToggleGlobal,
                                cx,
                            )),
                    )
                    .child(
                        card()
                            .px(px(18.))
                            .py(px(13.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(section(t(lang, S::StartupAndTray)))
                            .child(login)
                            .child(divider())
                            .child(self.toggle(
                                "tray-toggle",
                                t(lang, S::ShowTray),
                                t(lang, S::TrayScope),
                                !state.cfg.hide_tray,
                                Action::ToggleTray,
                                cx,
                            )),
                    )
                    .child(
                        card()
                            .px(px(18.))
                            .py(px(13.))
                            .flex()
                            .flex_col()
                            .gap(px(10.))
                            .child(section(t(lang, S::InterfaceAndConfig)))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(t(lang, S::Language))
                                    .child(self.button(
                                        "language",
                                        if lang == Lang::En {
                                            "简体中文"
                                        } else {
                                            "English"
                                        },
                                        Action::Language,
                                        false,
                                        cx,
                                    )),
                            )
                            .child(divider())
                            .child(
                                row()
                                    .justify_between()
                                    .gap(px(16.))
                                    .child(t(lang, S::ConfigFile))
                                    .child(
                                        caption(config::path().display().to_string())
                                            .min_w_0()
                                            .truncate(),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .pt(px(5.))
                            .child(caption(t(lang, S::ExitAppDescription)))
                            .child(self.button(
                                "quit",
                                t(lang, S::ExitApp),
                                Action::Quit,
                                false,
                                cx,
                            )),
                    ),
            )
            .into_any_element()
    }

    fn gesture_canvas(&self, pattern: &str, drawing: bool, cx: &Context<Self>) -> AnyElement {
        let path = if drawing {
            self.stroke.clone()
        } else {
            pattern_points(pattern)
        };
        let progress = self
            .replay
            .map_or(1., |start| (start.elapsed().as_secs_f32() / 0.65).min(1.));
        let trace = if drawing {
            Trace::Drawing
        } else {
            Trace::Preview(progress)
        };
        let bounds_cell = self.drawing_bounds.clone();
        let visual = canvas(
            move |bounds, _, _| {
                bounds_cell.set(bounds);
            },
            move |bounds, (), window, _| paint_gesture(bounds, &path, trace, window),
        )
        .size_full();
        let area = div()
            .id("gesture-canvas")
            .relative()
            .h(px(206.))
            .flex_shrink_0()
            .w_full()
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(BORDER))
            .bg(rgb(GRID))
            .overflow_hidden()
            .child(visual);
        if !drawing {
            let lang = self.model.borrow().lang();
            return area
                .child(
                    div()
                        .absolute()
                        .bottom(px(13.))
                        .left(px(8.))
                        .right(px(8.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .truncate()
                                .bg(rgb(GRID))
                                .text_color(rgb(SUB))
                                .text_size(px(12.))
                                .px(px(7.))
                                .child(direction_words(lang, pattern)),
                        ),
                )
                .into_any_element();
        }
        area.cursor_crosshair()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.gesture_state.start(None);
                    this.stroke.clear();
                    this.stroke
                        .push(event.position - this.drawing_bounds.get().origin);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.gesture_state.active {
                    let current = event.position - this.drawing_bounds.get().origin;
                    if let Some(previous) = this.stroke.last() {
                        this.gesture_state.feed(
                            f32::from(current.x - previous.x).round() as i32,
                            f32::from(current.y - previous.y).round() as i32,
                        );
                    }
                    this.stroke.push(current);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.finish_drawing(window, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.finish_drawing(window, cx)),
            )
            .into_any_element()
    }

    fn finish_drawing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.gesture_state.active {
            return;
        }
        if let Some(pattern) = self.gesture_state.finish() {
            let mut state = self.model.borrow_mut();
            if let Some(gesture) = state.current_gesture_mut() {
                gesture.pattern = pattern.recorded();
                state.dirty = true;
            }
            state.drawing = false;
        }
        self.sync_inputs(window, cx);
        cx.notify();
    }
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.model.borrow().clone();
        let lang = state.lang();
        let compact = window.viewport_size().width < px(1000.);
        if let Some(start) = self.replay {
            if start.elapsed() < Duration::from_millis(650) {
                window.request_animation_frame();
            } else {
                self.replay = None;
            }
        }
        let mut main = div().flex_1().min_w_0().h_full().flex().flex_col();
        if !self.permissions {
            main = main.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(rgb(0xfff6e5))
                    .border_1()
                    .border_color(rgb(0xf0d9ac))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(t(lang, S::PermTitle)),
                            )
                            .child(div().text_size(px(11.)).child(t(
                                lang,
                                if self.fixed {
                                    S::PermFixDone
                                } else {
                                    S::PermBody
                                },
                            ))),
                    )
                    .child(self.button(
                        "fix-permissions",
                        t(
                            lang,
                            if self.fixing {
                                S::PermFixRunning
                            } else {
                                S::PermFixButton
                            },
                        ),
                        Action::FixPermissions,
                        false,
                        cx,
                    )),
            );
        }
        main = main.child(match state.page {
            Page::Groups => self.group_page(&state, compact, cx),
            Page::Settings => self.settings(&state, cx),
        });
        let mut content = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .child(self.sidebar(&state, compact, cx))
            .child(main.child(self.footer(&state, compact, cx)));
        if let Some(message) = &self.toast {
            content = content.child(
                div()
                    .absolute()
                    .bottom(px(70.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .max_w(px(480.))
                            .px(px(18.))
                            .py(px(10.))
                            .rounded(px(10.))
                            .shadow_lg()
                            .bg(rgb(INK))
                            .text_color(rgb(0xffffff))
                            .text_size(px(12.))
                            .child(message.clone()),
                    ),
            );
        }
        let active = state.cfg.enabled && self.permissions;
        let status = if !self.permissions {
            S::PermTitle
        } else if active {
            S::Running
        } else {
            S::Paused
        };
        let mark = div()
            .size(px(30.))
            .rounded(px(9.))
            .bg(gradient(135., 0xa498ff, 0x6549ed))
            .child(
                Icon::empty()
                    .data(LOGO)
                    .with_size(px(30.))
                    .text_color(rgb(WHITE)),
            );
        let titlebar = TitleBar::new()
            .bg(rgb(0xfafafd))
            .h(px(56.))
            .border_color(rgb(BORDER))
            .child(
                row().pl(px(8.)).gap(px(10.)).child(mark).child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .child("ArcGlyph"),
                ),
            )
            .child(
                row()
                    .id("global-state")
                    .mr(px(18.))
                    .gap(px(9.))
                    .text_size(px(13.))
                    .text_color(rgb(SUB))
                    .cursor_pointer()
                    .hover(|s| s.text_color(rgb(ACCENT)))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.dispatch(Action::Settings, window, cx)
                    }))
                    .child(div().size(px(8.)).rounded_full().bg(rgb(if active {
                        0x27bf90
                    } else {
                        MUTED
                    })))
                    .child(t(lang, status)),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(WHITE))
            .text_color(rgb(INK))
            .font_family("Noto Sans CJK SC")
            .text_size(px(14.))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key_down))
            .child(titlebar)
            .child(content)
    }
}

impl Preferences {
    fn footer(&self, state: &Model, compact: bool, cx: &Context<Self>) -> AnyElement {
        let lang = state.lang();
        row()
            .flex_shrink_0()
            .h(px(62.))
            .px(px(24.))
            .gap(px(15.))
            .border_t_1()
            .border_color(rgb(BORDER))
            .text_color(rgb(MUTED))
            .text_size(px(13.))
            .child(row().flex_1().min_w_0().gap(px(9.)).when(
                !compact && state.page == Page::Groups,
                |d| {
                    d.child(icon(IconName::Mouse, 16.))
                        .child(div().truncate().child(t(lang, S::Usage)))
                },
            ))
            .child(t(lang, if state.dirty { S::Unsaved } else { S::Synced }))
            .child(
                Button::new("save")
                    .primary()
                    .h(px(35.))
                    .px(px(18.))
                    .icon(icon(IconName::Check, 16.))
                    .text_size(px(13.))
                    .label(t(lang, S::Save))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.dispatch(Action::Save, window, cx)),
                    ),
            )
            .into_any_element()
    }
}

fn row() -> gpui::Div {
    div().flex().items_center()
}

fn heading(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .min_w_0()
        .truncate()
        .text_size(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn field_label(text: &'static str) -> gpui::Div {
    div()
        .text_size(px(13.))
        .text_color(rgb(SUB))
        .font_weight(FontWeight::MEDIUM)
        .child(text)
}

fn icon(name: IconName, size: f32) -> Icon {
    Icon::new(name).with_size(px(size))
}

fn nav_item(selected: bool) -> gpui::Div {
    row()
        .h(px(42.))
        .flex_shrink_0()
        .gap(px(12.))
        .px(px(13.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_color(rgb(if selected { ACCENT } else { SUB }))
        .when(selected, |d| {
            d.bg(rgb(SELECTED)).font_weight(FontWeight::SEMIBOLD)
        })
        .when(!selected, |d| d.hover(|s| s.bg(rgb(BORDER))))
}

fn group_icon(group: &GroupCfg) -> IconName {
    if group.apps.is_empty() {
        return IconName::Globe;
    }
    let ids = group.apps.join(" ").to_ascii_lowercase();
    let has = |names: &[&str]| names.iter().any(|name| ids.contains(name));
    if has(&["chrome", "chromium", "firefox", "edge", "brave", "vivaldi"]) {
        IconName::AppWindow
    } else if has(&["dolphin", "nautilus", "thunar", "nemo"]) {
        IconName::Folder
    } else if has(&[
        "terminal",
        "konsole",
        "kitty",
        "alacritty",
        "wezterm",
        "ghostty",
    ]) {
        IconName::Terminal
    } else if has(&["mpv", "vlc", "haruna"]) {
        IconName::CirclePlay
    } else {
        IconName::Layers
    }
}

fn keycaps(keys: &[String], selected: bool) -> gpui::Div {
    let mut caps = row().gap(px(4.)).min_w_0().overflow_hidden();
    for key in keys.iter().map(|key| key_name(key)) {
        caps = caps.child(
            div()
                .px(px(5.))
                .min_w(px(22.))
                .h(px(23.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(if selected { ACCENT } else { SUB }))
                .rounded(px(5.))
                .bg(rgb(if selected { 0xe6e2ff } else { SOFT }))
                .border_1()
                .border_color(rgb(if selected { 0xd4cdff } else { OUTLINE }))
                .child(key.to_owned()),
        );
    }
    caps
}

fn card() -> gpui::Div {
    div()
        .rounded(px(11.))
        .border_1()
        .border_color(rgb(BORDER))
        .bg(rgb(0xffffff))
}

fn divider() -> gpui::Div {
    div().h(px(1.)).w_full().flex_shrink_0().bg(rgb(BORDER))
}

fn caption(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn section(text: &'static str) -> gpui::Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn arrow(direction: char) -> char {
    match direction {
        '1' => '↙',
        '2' => '↓',
        '3' => '↘',
        '4' => '←',
        '6' => '→',
        '7' => '↖',
        '8' => '↑',
        '9' => '↗',
        _ => '·',
    }
}

fn direction_words(lang: Lang, pattern: &str) -> String {
    pattern
        .chars()
        .map(|direction| {
            format!(
                "{}  {}",
                arrow(direction),
                t(
                    lang,
                    match direction {
                        '1' => S::DirDownLeft,
                        '2' => S::DirDown,
                        '3' => S::DirDownRight,
                        '4' => S::DirLeft,
                        '6' => S::DirRight,
                        '7' => S::DirUpLeft,
                        '8' => S::DirUp,
                        _ => S::DirUpRight,
                    },
                )
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn key_name(key: &str) -> &str {
    match key {
        "LEFTCTRL" | "RIGHTCTRL" => "Ctrl",
        "LEFTSHIFT" | "RIGHTSHIFT" => "Shift",
        "LEFTALT" | "RIGHTALT" => "Alt",
        "LEFTMETA" | "RIGHTMETA" => "Super",
        "LEFT" => "←",
        "RIGHT" => "→",
        "UP" => "↑",
        "DOWN" => "↓",
        "HOME" => "Home",
        "END" => "End",
        other => other,
    }
}

fn evdev_key(key: &str) -> Option<String> {
    let named = match key {
        "enter" => "ENTER",
        "tab" => "TAB",
        "space" => "SPACE",
        "backspace" => "BACKSPACE",
        "delete" => "DELETE",
        "insert" => "INSERT",
        "home" => "HOME",
        "end" => "END",
        "pageup" => "PAGEUP",
        "pagedown" => "PAGEDOWN",
        "up" => "UP",
        "down" => "DOWN",
        "left" => "LEFT",
        "right" => "RIGHT",
        "-" => "MINUS",
        "=" => "EQUAL",
        "[" => "LEFTBRACE",
        "]" => "RIGHTBRACE",
        ";" => "SEMICOLON",
        "'" => "APOSTROPHE",
        "`" => "GRAVE",
        "\\" => "BACKSLASH",
        "," => "COMMA",
        "." => "DOT",
        "/" => "SLASH",
        value if value.len() == 1 && value.as_bytes()[0].is_ascii_alphanumeric() => {
            return Some(value.to_ascii_uppercase())
        }
        value
            if value.starts_with('f')
                && value[1..]
                    .parse::<u8>()
                    .is_ok_and(|n| (1..=24).contains(&n)) =>
        {
            return Some(value.to_ascii_uppercase())
        }
        _ => return None,
    };
    Some(named.into())
}

fn pattern_points(pattern: &str) -> Vec<Point<Pixels>> {
    let mut points = vec![point(px(0.), px(0.))];
    for direction in pattern.chars() {
        let (x, y) = match direction {
            '1' => (-1., 1.),
            '2' => (0., 1.),
            '3' => (1., 1.),
            '4' => (-1., 0.),
            '6' => (1., 0.),
            '7' => (-1., -1.),
            '8' => (0., -1.),
            '9' => (1., -1.),
            _ => continue,
        };
        points.push(*points.last().unwrap() + point(px(x), px(y)));
    }
    points
}

fn gradient(angle: f32, start: u32, end: u32) -> gpui::Background {
    gpui::linear_gradient(
        angle,
        gpui::linear_color_stop(rgb(start), 0.),
        gpui::linear_color_stop(rgb(end), 1.),
    )
}

#[derive(Clone, Copy)]
enum Trace {
    Mini(u32),
    Preview(f32),
    Drawing,
}

fn paint_gesture(
    bounds: Bounds<Pixels>,
    points: &[Point<Pixels>],
    trace: Trace,
    window: &mut Window,
) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let mini = matches!(trace, Trace::Mini(_));
    let drawing = matches!(trace, Trace::Drawing);
    if !mini {
        for x in (0..width as usize / 16).map(|x| x as f32 * 16. + width % 16. / 2. + 8.) {
            for y in (0..height as usize / 16).map(|y| y as f32 * 16. + height % 16. / 2. + 8.) {
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + point(px(x), px(y)), size(px(1.5), px(1.5))),
                    rgb(0xdedef0),
                ));
            }
        }
    }
    if points.len() < 2 {
        return;
    }
    let mut points = points.to_vec();
    if !drawing {
        let mut min = points[0];
        let mut max = points[0];
        for p in &points {
            min.x = min.x.min(p.x);
            min.y = min.y.min(p.y);
            max.x = max.x.max(p.x);
            max.y = max.y.max(p.y);
        }
        let (w, h) = if mini { (23., 16.) } else { (164., 96.) };
        let scale = (w / f32::from(max.x - min.x)).min(h / f32::from(max.y - min.y));
        let center = point(
            px(width / 2.),
            px(height / 2. - if mini { 0. } else { 10. }),
        );
        for p in &mut points {
            *p = center + (*p - (min + max) * 0.5) * scale;
        }
        // Offset the return leg of a reversal so neither direction hides the other.
        if points.len() == 3 && points[0] == points[2] {
            let delta = points[1] - points[0];
            let offset = point(-delta.y, delta.x) * 0.14;
            points[0] -= offset;
            points[2] += offset;
            points.insert(2, points[1] + offset);
            points[1] -= offset;
        }
        if let Trace::Preview(progress) = trace {
            if progress < 1. {
                let position = progress * (points.len() - 1) as f32;
                let i = position.floor() as usize;
                points[i + 1] = points[i] + (points[i + 1] - points[i]) * position.fract();
                points.truncate(i + 2);
            }
        }
    }
    let mut builder =
        PathBuilder::fill().with_style(gpui::PathStyle::Stroke(gpui::StrokeOptions {
            line_width: if mini { 1.9 } else { 4.5 },
            line_join: gpui::LineJoin::Round,
            line_cap: gpui::LineCap::Round,
            ..Default::default()
        }));
    builder.move_to(bounds.origin + points[0]);
    for p in &points[1..] {
        builder.line_to(bounds.origin + *p);
    }
    if !drawing {
        let end = points[points.len() - 1];
        let delta = end - points[points.len() - 2];
        let angle = f32::from(delta.y).atan2(f32::from(delta.x));
        let length = if mini { 5.5 } else { 19. };
        let angle_offset = std::f32::consts::FRAC_PI_4;
        for offset in [-angle_offset, angle_offset] {
            builder.move_to(bounds.origin + end);
            builder.line_to(
                bounds.origin + end
                    - point(
                        px((angle + offset).cos() * length),
                        px((angle + offset).sin() * length),
                    ),
            );
        }
    }
    if let Ok(path) = builder.build() {
        match trace {
            Trace::Mini(color) => window.paint_path(path, rgb(color)),
            _ => window.paint_path(path, gradient(90., 0x60bbff, 0xab80ff)),
        }
    }
    let mut dot = |r: f32, color| {
        window.paint_quad(
            fill(
                Bounds::new(
                    bounds.origin + points[0] - point(px(r), px(r)),
                    size(px(r * 2.), px(r * 2.)),
                ),
                rgb(color),
            )
            .corner_radii(px(r)),
        )
    };
    if let Trace::Mini(color) = trace {
        dot(1.9, color);
    } else if !drawing {
        dot(8., 0x60bbff);
        dot(4., GRID);
    }
}
