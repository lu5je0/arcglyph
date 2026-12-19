use anyhow::{Context, Result};
use evdev::{
    uinput::{VirtualDevice, VirtualDeviceBuilder},
    AttributeSet, EventType, InputEvent, Key, RelativeAxisType,
};
use std::{io, sync::mpsc, thread, time::Duration};

/// Only the libinput plugin interprets these REL_MISC pulses as right clicks.
/// The virtual node's lifetime tells the plugin when to filter the source.
pub(crate) struct RightRelay(VirtualDevice);

impl RightRelay {
    pub fn new(source: &evdev::Device) -> Result<Self> {
        let id = source.input_id();
        let name = format!(
            "arcglyph-right:{:04x}:{:04x}:{:04x}:{}",
            id.bus_type().0,
            id.vendor(),
            id.product(),
            source.name().context("unnamed mouse")?
        );
        // evdev 0.12 asserts that the name plus NUL is strictly under 80 bytes.
        anyhow::ensure!(
            name.len() <= 78,
            "mouse name too long for a right-button relay"
        );
        let buttons: AttributeSet<_> = [Key::BTN_LEFT, Key::BTN_RIGHT].into_iter().collect();
        let axes: AttributeSet<_> = [
            RelativeAxisType::REL_X,
            RelativeAxisType::REL_Y,
            RelativeAxisType::REL_MISC,
        ]
        .into_iter()
        .collect();
        Ok(Self(
            VirtualDeviceBuilder::new()?
                .name(&name)
                .input_id(evdev::InputId::new(
                    evdev::BusType::BUS_VIRTUAL,
                    0x4152,
                    1,
                    1,
                ))
                .with_keys(&buttons)?
                .with_relative_axes(&axes)?
                .build()?,
        ))
    }

    pub fn button(&mut self, value: i32) -> io::Result<()> {
        if value == 0 || value == 1 {
            self.0.emit(&[InputEvent::new(
                EventType::RELATIVE,
                RelativeAxisType::REL_MISC.0,
                if value == 1 { 1 } else { -1 },
            )])?;
        }
        Ok(())
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
