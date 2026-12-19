use anyhow::{Context, Result};
use evdev::{EventType, InputEvent, Key, RelativeAxisType};
use nix::poll::{PollFd, PollFlags};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::{
    config, devices, focus,
    gesture::{self, GestureState},
    injector,
    overlay::{Cmd as OverlayCmd, Overlay},
};

struct Mouse {
    path: PathBuf,
    device: evdev::Device,
    relay: injector::RightRelay,
    state: GestureState,
}

pub fn run() -> Result<()> {
    let (mut global_enabled, mut gestures) = config::load()?;
    eprintln!(
        "loaded {} gestures (global enabled={})",
        gestures.len(),
        global_enabled
    );

    let shortcuts = injector::shortcut_worker()?;

    let overlay = Overlay::spawn().context("spawn overlay thread")?;
    let (focus_tracker, _focus_handle) = focus::spawn().unwrap_or_else(|e| {
        eprintln!("focus tracker disabled: {:#}", e);
        (focus::FocusTracker::default(), focus::FocusHandle::inert())
    });

    let inotify_fd = setup_config_watch();

    let input_dir = Path::new(devices::INPUT_DIR);
    let input_watch = devices::watch_inputs(input_dir).context("watch /dev/input")?;
    let mut pending = devices::PendingInputs::startup(input_dir)?;

    // Keep the fixed watches at the front, even when the last mouse leaves.
    let mut devs: Vec<Mouse> = Vec::new();
    let mut fds = vec![PollFd::new(input_watch.as_fd(), PollFlags::POLLIN)];
    if let Some(ref ifd) = inotify_fd {
        fds.push(PollFd::new(ifd.as_fd(), PollFlags::POLLIN));
    }
    let mouse_start = fds.len();

    loop {
        for path in pending.take_ready(Instant::now()) {
            if devs.iter().any(|active| active.path == path) {
                continue;
            }
            let dev = match open_mouse(&path) {
                Ok(Some(dev)) => dev,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!("skipping {}: {e:#}", path.display());
                    continue;
                }
            };
            // SAFETY: remove the poll entry before dropping its evdev device.
            let fd = unsafe { BorrowedFd::borrow_raw(dev.device.as_raw_fd()) };
            devs.push(dev);
            fds.push(PollFd::new(fd, PollFlags::POLLIN));
        }

        match nix::poll::poll(&mut fds, pending.timeout(Instant::now())) {
            Err(nix::errno::Errno::EINTR) | Ok(0) => continue,
            Err(e) => return Err(e.into()),
            Ok(_) => {}
        }

        let input_flags = fds[0].revents().unwrap_or(PollFlags::POLLERR);
        if input_flags.intersects(POLL_FAILURE) {
            anyhow::bail!("input watch failed: {input_flags:?}");
        }
        if input_flags.contains(PollFlags::POLLIN) {
            pending.collect(&input_watch, input_dir)?;
        }

        if let Some(ref ifd) = inotify_fd {
            let revents = fds[1].revents().unwrap_or(PollFlags::POLLERR);
            if revents.intersects(POLL_FAILURE) {
                anyhow::bail!("config watch failed: {revents:?}");
            }
            if revents.contains(PollFlags::POLLIN) {
                drain_inotify(ifd);
                match config::load() {
                    Ok((enabled, gs)) => {
                        global_enabled = enabled;
                        gestures = gs;
                        eprintln!(
                            "config reloaded: {} gestures (global enabled={})",
                            gestures.len(),
                            global_enabled
                        );
                    }
                    Err(e) => eprintln!("config reload failed: {:#}", e),
                }
            }
        }

        let mut i = 0;
        while i < devs.len() {
            let flags = fds[mouse_start + i].revents().unwrap_or(PollFlags::POLLERR);
            if !flags.intersects(PollFlags::POLLIN | POLL_FAILURE) {
                i += 1;
                continue;
            }
            let mouse = &mut devs[i];
            let Some(events) = read_mouse(flags, || mouse.device.fetch_events())? else {
                // HUP/ERR keep waking poll even when there is no input to read.
                fds.remove(mouse_start + i);
                let mouse = devs.remove(i);
                eprintln!("mouse disconnected: {}", mouse.path.display());
                if mouse.state.active {
                    overlay.send(OverlayCmd::Finish);
                }
                // Dropping the relay restores native right clicks in libinput.
                continue;
            };
            i += 1;
            let state = &mut mouse.state;
            let mut motion = (0, 0);
            for ev in events {
                // A single mouse report can deliver X and Y as separate events.
                // Sample them together so a fast diagonal is not split into two axes.
                if state.active && ev.event_type() == EventType::RELATIVE {
                    if ev.code() == RelativeAxisType::REL_X.0 {
                        motion.0 += ev.value();
                    } else if ev.code() == RelativeAxisType::REL_Y.0 {
                        motion.1 += ev.value();
                    }
                    continue;
                }
                let (dx, dy) = std::mem::take(&mut motion);
                if dx != 0 || dy != 0 {
                    state.feed(dx, dy);
                    if !state.overlay_started && state.moved_enough() {
                        state.overlay_started = true;
                        overlay.send(OverlayCmd::Start);
                    }
                    if state.overlay_started {
                        overlay.send(OverlayCmd::Move(dx, dy));
                    }
                }
                if ev.event_type() == EventType::KEY && ev.code() == Key::BTN_RIGHT.code() {
                    let action = right_button_action(
                        ev,
                        state,
                        &gestures,
                        global_enabled,
                        |cmd| overlay.send(cmd),
                        || focus_tracker.snapshot(),
                    );
                    match action {
                        RightAction::Shortcut(keys) => {
                            if shortcuts.send(keys).is_err() {
                                eprintln!("shortcut worker unavailable");
                            }
                        }
                        RightAction::Consume => {}
                        RightAction::Click => {
                            mouse.relay.button(1)?;
                            mouse.relay.button(0)?;
                        }
                        RightAction::Forward => mouse.relay.button(ev.value())?,
                    }
                }
            }
        }
    }
}

fn open_mouse(path: &Path) -> Result<Option<Mouse>> {
    let Some(device) = devices::open_mouse(path)? else {
        return Ok(None);
    };
    let relay = injector::RightRelay::new(&device)?;
    eprintln!(
        "observing {} ({})",
        path.display(),
        device.name().unwrap_or("unknown")
    );
    Ok(Some(Mouse {
        path: path.to_owned(),
        device,
        relay,
        state: GestureState::new(),
    }))
}

const POLL_FAILURE: PollFlags = PollFlags::POLLHUP
    .union(PollFlags::POLLERR)
    .union(PollFlags::POLLNVAL);

fn read_mouse<T>(
    flags: PollFlags,
    read: impl FnOnce() -> std::io::Result<T>,
) -> std::io::Result<Option<T>> {
    if flags.intersects(POLL_FAILURE) {
        return Ok(None);
    }
    // A mouse can also disappear between poll and the evdev read.
    match read() {
        Err(e) if e.raw_os_error() == Some(nix::libc::ENODEV) => Ok(None),
        result => result.map(Some),
    }
}

fn setup_config_watch() -> Option<nix::sys::inotify::Inotify> {
    let p = config::path();
    let dir = p.parent()?;
    if !dir.exists() {
        std::fs::create_dir_all(dir).ok()?;
    }
    let inotify = nix::sys::inotify::Inotify::init(
        nix::sys::inotify::InitFlags::IN_NONBLOCK | nix::sys::inotify::InitFlags::IN_CLOEXEC,
    )
    .ok()?;
    inotify
        .add_watch(
            dir,
            nix::sys::inotify::AddWatchFlags::IN_CLOSE_WRITE
                | nix::sys::inotify::AddWatchFlags::IN_MOVED_TO,
        )
        .ok()?;
    eprintln!("watching config dir: {}", dir.display());
    Some(inotify)
}

fn drain_inotify(inotify: &nix::sys::inotify::Inotify) {
    loop {
        match inotify.read_events() {
            Ok(events) if events.is_empty() => break,
            Ok(_) => continue,
            Err(_) => break,
        }
    }
}

enum RightAction {
    Consume,
    Forward,
    Click,
    Shortcut(Vec<Key>),
}

fn right_button_action(
    ev: InputEvent,
    state: &mut GestureState,
    gestures: &[config::Gesture],
    global_enabled: bool,
    overlay: impl FnOnce(OverlayCmd),
    focus: impl FnOnce() -> (Option<String>, bool, bool),
) -> RightAction {
    match ev.value() {
        1 => {
            if global_enabled {
                let (app, fullscreen, cursor_inside) = focus();
                if !fullscreen
                    && cursor_inside
                    && gesture::has_gestures_for_app(gestures, app.as_deref())
                {
                    state.start(app);
                    overlay(OverlayCmd::Prepare);
                    return RightAction::Consume;
                }
            }
            state.bypass = true;
            RightAction::Forward
        }
        // A device can appear with its right button already held. Never
        // synthesize a new click for a press this daemon did not observe.
        0 if state.bypass || !state.active => {
            state.bypass = false;
            RightAction::Forward
        }
        0 => {
            let moved = state.overlay_started;
            let matched = state.finish();
            overlay(OverlayCmd::Finish);
            match matched.and_then(|pattern| pattern.pick(gestures, state.app_id.as_deref())) {
                Some(keys) => RightAction::Shortcut(keys),
                None if !moved => RightAction::Click,
                None => RightAction::Consume,
            }
        }
        _ => RightAction::Forward,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nix::poll::PollTimeout;
    use std::io;

    fn right(state: &mut GestureState, value: i32, enabled: bool) -> RightAction {
        right_with_overlay(state, value, enabled, |_| {})
    }

    fn right_with_overlay(
        state: &mut GestureState,
        value: i32,
        enabled: bool,
        overlay: impl FnOnce(OverlayCmd),
    ) -> RightAction {
        let gesture = config::Gesture {
            pattern: "6".into(),
            keys: vec![Key::KEY_F5],
            enabled: true,
            apps: vec![],
            label: None,
        };
        right_button_action(
            InputEvent::new(EventType::KEY, Key::BTN_RIGHT.code(), value),
            state,
            &[gesture],
            enabled,
            overlay,
            || (None, false, true),
        )
    }

    #[test]
    fn press_prepares_an_invisible_trail_and_click_clears_it() {
        let mut state = GestureState::new();
        let mut commands = Vec::new();
        let mut record = |cmd| commands.push(cmd);
        right_with_overlay(&mut state, 1, false, &mut record);
        right_with_overlay(&mut state, 0, false, &mut record);
        right_with_overlay(&mut state, 1, true, &mut record);
        assert!(state.active && !state.overlay_started);
        state.feed(1, 1);
        assert!(!state.moved_enough());
        let action = right_with_overlay(&mut state, 0, true, &mut record);
        assert!(matches!(action, RightAction::Click));
        assert!(matches!(
            commands.as_slice(),
            [OverlayCmd::Prepare, OverlayCmd::Finish]
        ));
    }

    #[test]
    fn only_a_withheld_stationary_press_becomes_a_click() {
        let mut state = GestureState::new();
        assert!(matches!(right(&mut state, 0, true), RightAction::Forward));
        assert!(matches!(right(&mut state, 1, false), RightAction::Forward));
        assert!(matches!(right(&mut state, 0, true), RightAction::Forward));
        assert!(matches!(right(&mut state, 1, true), RightAction::Consume));
        assert!(matches!(right(&mut state, 0, true), RightAction::Click));
    }

    #[test]
    fn matched_and_unmatched_strokes_never_replay_a_click() {
        for dx in [100, -100] {
            let mut state = GestureState::new();
            assert!(matches!(right(&mut state, 1, true), RightAction::Consume));
            state.feed(dx, 0);
            state.overlay_started = true;
            let action = right(&mut state, 0, true);
            if dx > 0 {
                assert!(matches!(action, RightAction::Shortcut(keys) if keys == [Key::KEY_F5]));
            } else {
                assert!(matches!(action, RightAction::Consume));
            }
        }
    }

    #[test]
    fn hangup_wins_even_with_pending_input() {
        let (reader, writer) = nix::unistd::pipe().unwrap();
        nix::unistd::write(&writer, &[1]).unwrap();
        drop(writer);
        let mut fds = [PollFd::new(reader.as_fd(), PollFlags::POLLIN)];
        nix::poll::poll(&mut fds, PollTimeout::ZERO).unwrap();
        let flags = fds[0].revents().unwrap();
        assert!(flags.contains(PollFlags::POLLHUP | PollFlags::POLLIN));
        assert_eq!(read_mouse(flags, || Ok(1)).unwrap(), None);
    }

    #[test]
    fn poll_errors_skip_the_device_read() {
        for flags in [PollFlags::POLLERR, PollFlags::POLLNVAL, PollFlags::POLLHUP] {
            let result = read_mouse::<()>(flags, || panic!("read after disconnect"));
            assert!(result.unwrap().is_none());
        }
    }

    #[test]
    fn device_can_disappear_after_poll() {
        let ready = PollFlags::POLLIN;
        let gone = io::Error::from_raw_os_error(nix::libc::ENODEV);
        assert_eq!(read_mouse::<()>(ready, || Err(gone)).unwrap(), None);
        assert_eq!(read_mouse(ready, || Ok(42)).unwrap(), Some(42));
        assert!(read_mouse::<()>(ready, || Err(io::Error::other("read failed"))).is_err());
    }
}
