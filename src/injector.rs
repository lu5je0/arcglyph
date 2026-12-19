use anyhow::{Context, Result};
use evdev::{
    uinput::{VirtualDevice, VirtualDeviceBuilder},
    AttributeSet, EventType, InputEvent, InputEventKind, Key, RelativeAxisType, Synchronization,
};
use std::{io, sync::mpsc, thread, time::Duration};

/// Reuse the buffer across reports. VirtualDevice::emit appends SYN_REPORT,
/// so the physical marker triggers a write but is never sent as payload.
pub(crate) struct MouseReports<F> {
    pending: Vec<InputEvent>,
    emit: F,
}

impl<F: FnMut(&[InputEvent]) -> io::Result<()>> MouseReports<F> {
    pub fn new(emit: F) -> Self {
        Self {
            pending: Vec::with_capacity(8),
            emit,
        }
    }

    pub fn push(&mut self, ev: InputEvent) -> io::Result<()> {
        if matches!(
            ev.kind(),
            InputEventKind::Synchronization(Synchronization::SYN_REPORT)
        ) {
            return self.flush();
        }
        self.pending.push(ev);
        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            (self.emit)(&self.pending)?;
            self.pending.clear();
        }
        Ok(())
    }

    pub fn right_click(&mut self, release: InputEvent) -> io::Result<()> {
        // The original press was withheld during gesture recognition. The
        // compositor needs to see the press and release in separate reports.
        self.pending
            .push(InputEvent::new(EventType::KEY, Key::BTN_RIGHT.code(), 1));
        self.flush()?;
        self.pending.push(release);
        Ok(())
    }
}

pub fn build_virtual_mouse() -> Result<VirtualDevice> {
    let mut keys = AttributeSet::<Key>::new();
    for k in [
        Key::BTN_LEFT,
        Key::BTN_RIGHT,
        Key::BTN_MIDDLE,
        Key::BTN_SIDE,
        Key::BTN_EXTRA,
        Key::BTN_FORWARD,
        Key::BTN_BACK,
    ] {
        keys.insert(k);
    }
    let mut rel = AttributeSet::<RelativeAxisType>::new();
    rel.insert(RelativeAxisType::REL_X);
    rel.insert(RelativeAxisType::REL_Y);
    rel.insert(RelativeAxisType::REL_WHEEL);
    rel.insert(RelativeAxisType::REL_HWHEEL);
    rel.insert(RelativeAxisType::REL_WHEEL_HI_RES);
    rel.insert(RelativeAxisType::REL_HWHEEL_HI_RES);

    VirtualDeviceBuilder::new()?
        .name("arcglyph-virtual-mouse")
        .with_keys(&keys)?
        .with_relative_axes(&rel)?
        .build()
        .context("build virtual mouse (need /dev/uinput permission)")
}

pub fn build_virtual_keyboard() -> Result<VirtualDevice> {
    let mut keys = AttributeSet::<Key>::new();
    for code in 1u16..=248 {
        keys.insert(Key::new(code));
    }
    VirtualDeviceBuilder::new()?
        .name("arcglyph-virtual-keyboard")
        .with_keys(&keys)?
        .build()
        .context("build virtual keyboard")
}

pub(crate) fn shortcut_worker() -> Result<mpsc::Sender<Vec<Key>>> {
    let mut keyboard = build_virtual_keyboard()?;
    spawn_shortcut_worker(move |keys| {
        if let Err(err) = emit_shortcut(&mut keyboard, keys) {
            // A failed write may leave a modifier pressed on the shared device.
            for key in keys.iter().rev() {
                let _ = keyboard.emit(&[InputEvent::new(EventType::KEY, key.code(), 0)]);
            }
            return Err(err);
        }
        Ok(())
    })
}

// A single FIFO worker owns the keyboard. The delays between key events
// must neither block mouse reads nor interleave consecutive shortcuts.
fn spawn_shortcut_worker(
    mut inject: impl FnMut(&[Key]) -> Result<()> + Send + 'static,
) -> Result<mpsc::Sender<Vec<Key>>> {
    let (tx, rx) = mpsc::channel::<Vec<Key>>();
    thread::Builder::new()
        .name("arcglyph-keys".into())
        .spawn(move || {
            for keys in rx {
                if let Err(err) = inject(&keys) {
                    eprintln!("shortcut injection failed: {err:#}");
                }
            }
        })
        .context("spawn shortcut worker")?;
    Ok(tx)
}

pub fn emit_shortcut(kbd: &mut VirtualDevice, keys: &[Key]) -> Result<()> {
    for k in keys {
        kbd.emit(&[InputEvent::new(EventType::KEY, k.code(), 1)])?;
        thread::sleep(Duration::from_millis(5));
    }
    for k in keys.iter().rev() {
        kbd.emit(&[InputEvent::new(EventType::KEY, k.code(), 0)])?;
        thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

pub fn emit_right_click(mouse: &mut VirtualDevice) -> Result<()> {
    mouse.emit(&[InputEvent::new(EventType::KEY, Key::BTN_RIGHT.code(), 1)])?;
    thread::sleep(Duration::from_millis(15));
    mouse.emit(&[InputEvent::new(EventType::KEY, Key::BTN_RIGHT.code(), 0)])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sync() -> InputEvent {
        InputEvent::new(EventType::SYNCHRONIZATION, Synchronization::SYN_REPORT.0, 0)
    }

    #[test]
    fn diagonal_motion_emits_once_per_hardware_report() -> io::Result<()> {
        let mut count = 0;
        let mut reports = MouseReports::new(|events| {
            assert_eq!(events.len(), 2);
            assert_eq!(
                events[0].kind(),
                InputEventKind::RelAxis(RelativeAxisType::REL_X)
            );
            assert_eq!(
                events[1].kind(),
                InputEventKind::RelAxis(RelativeAxisType::REL_Y)
            );
            count += 1;
            Ok(())
        });
        for _ in 0..8000 {
            reports.push(InputEvent::new(
                EventType::RELATIVE,
                RelativeAxisType::REL_X.0,
                2,
            ))?;
            reports.push(InputEvent::new(
                EventType::RELATIVE,
                RelativeAxisType::REL_Y.0,
                -1,
            ))?;
            reports.push(sync())?;
        }
        reports.flush()?;
        assert_eq!(count, 8000);
        Ok(())
    }

    #[test]
    fn preserves_button_and_wheel_order_and_ignores_empty_reports() -> io::Result<()> {
        let mut sent = Vec::new();
        let mut reports = MouseReports::new(|events| {
            sent.push(
                events
                    .iter()
                    .map(|ev| (ev.kind(), ev.value()))
                    .collect::<Vec<_>>(),
            );
            Ok(())
        });
        reports.push(sync())?;
        reports.push(InputEvent::new(EventType::KEY, Key::BTN_LEFT.code(), 1))?;
        reports.push(InputEvent::new(
            EventType::RELATIVE,
            RelativeAxisType::REL_WHEEL.0,
            -1,
        ))?;
        reports.push(sync())?;
        reports.push(InputEvent::new(EventType::KEY, Key::BTN_LEFT.code(), 0))?;
        reports.push(sync())?;
        assert_eq!(
            sent,
            [
                vec![
                    (InputEventKind::Key(Key::BTN_LEFT), 1),
                    (InputEventKind::RelAxis(RelativeAxisType::REL_WHEEL), -1)
                ],
                vec![(InputEventKind::Key(Key::BTN_LEFT), 0)],
            ]
        );
        Ok(())
    }

    #[test]
    fn deferred_right_click_keeps_press_and_release_separate() -> io::Result<()> {
        let mut sent = Vec::new();
        let mut reports = MouseReports::new(|events| {
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].kind(), InputEventKind::Key(Key::BTN_RIGHT));
            sent.push(events[0].value());
            Ok(())
        });
        reports.push(sync())?;
        reports.right_click(InputEvent::new(EventType::KEY, Key::BTN_RIGHT.code(), 0))?;
        reports.push(sync())?;
        assert_eq!(sent, [1, 0]);
        Ok(())
    }

    #[test]
    fn shortcuts_queue_in_order_while_keyboard_is_busy() -> Result<()> {
        let (started, received) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let timeout = Duration::from_secs(2);
        let tx = spawn_shortcut_worker(move |keys| {
            started.send((thread::current().id(), keys.to_vec()))?;
            if keys == [Key::KEY_F5] {
                wait.recv_timeout(timeout)?;
            }
            Ok(())
        })?;
        tx.send(vec![Key::KEY_F5])?;
        let (worker, first) = received.recv_timeout(timeout)?;
        assert_ne!(worker, thread::current().id());
        assert_eq!(first, [Key::KEY_F5]);
        tx.send(vec![Key::KEY_LEFTCTRL, Key::KEY_W])?;
        tx.send(vec![Key::KEY_F6])?;
        assert!(received.try_recv().is_err());
        resume.send(())?;
        assert_eq!(
            received.recv_timeout(timeout)?,
            (worker, vec![Key::KEY_LEFTCTRL, Key::KEY_W])
        );
        assert_eq!(received.recv_timeout(timeout)?, (worker, vec![Key::KEY_F6]));
        Ok(())
    }
}
