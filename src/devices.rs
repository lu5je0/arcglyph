use anyhow::{Context, Result};
use evdev::{AttributeSetRef, BusType, Device, Key, PropType, RelativeAxisType};
use nix::{
    poll::PollTimeout,
    sys::inotify::{AddWatchFlags as Watch, InitFlags, Inotify},
};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(crate) const INPUT_DIR: &str = "/dev/input";

fn is_event_node(name: &OsStr) -> bool {
    name.as_encoded_bytes()
        .strip_prefix(b"event")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.iter().all(u8::is_ascii_digit))
}

fn event_paths(dir: &Path) -> Result<BTreeSet<PathBuf>> {
    let mut paths = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if is_event_node(&entry.file_name()) {
            paths.insert(entry.path());
        }
    }
    Ok(paths)
}

/// Install before enumerating so a device plugged in during startup isn't missed.
pub(crate) fn watch_inputs(dir: &Path) -> Result<Inotify> {
    let watch = Inotify::init(InitFlags::IN_NONBLOCK | InitFlags::IN_CLOEXEC)?;
    // udev can grant access after the kernel creates the node.
    watch.add_watch(
        dir,
        Watch::IN_CREATE | Watch::IN_MOVED_TO | Watch::IN_ATTRIB,
    )?;
    Ok(watch)
}

pub(crate) struct PendingInputs {
    paths: BTreeSet<PathBuf>,
    deadline: Option<Instant>,
}

impl PendingInputs {
    pub fn startup(dir: &Path) -> Result<Self> {
        Ok(Self {
            paths: event_paths(dir)?,
            deadline: Some(Instant::now()),
        })
    }

    pub fn collect(&mut self, watch: &Inotify, dir: &Path) -> Result<()> {
        for event in watch.read_events()? {
            if event.mask.contains(Watch::IN_Q_OVERFLOW) {
                self.paths.extend(event_paths(dir)?);
            } else if let Some(name) = event.name.filter(|n| is_event_node(n)) {
                self.paths.insert(dir.join(name));
            }
        }
        // Coalesce a receiver's interfaces and let sysfs and udev catch up.
        // Never extend the deadline on subsequent events or delay mouse reads.
        if !self.paths.is_empty() && self.deadline.is_none() {
            self.deadline = Some(Instant::now() + Duration::from_millis(75));
        }
        Ok(())
    }

    pub fn timeout(&self, now: Instant) -> PollTimeout {
        let Some(deadline) = self.deadline else {
            return PollTimeout::NONE;
        };
        let ms = deadline
            .saturating_duration_since(now)
            .as_nanos()
            .div_ceil(1_000_000);
        PollTimeout::try_from(ms).unwrap_or(PollTimeout::MAX)
    }

    pub fn take_ready(&mut self, now: Instant) -> BTreeSet<PathBuf> {
        if self.deadline.is_some_and(|t| now >= t) {
            self.deadline = None;
            return std::mem::take(&mut self.paths);
        }
        BTreeSet::new()
    }
}

fn is_mouse(
    name: &str,
    bus: BusType,
    keys: &AttributeSetRef<Key>,
    axes: &AttributeSetRef<RelativeAxisType>,
    props: &AttributeSetRef<PropType>,
) -> bool {
    if bus == BusType::BUS_VIRTUAL
        || !keys.contains(Key::BTN_LEFT)
        || !keys.contains(Key::BTN_RIGHT)
        || !axes.contains(RelativeAxisType::REL_X)
        || !axes.contains(RelativeAxisType::REL_Y)
        || props.contains(PropType::POINTING_STICK)
        || props.contains(PropType::DIRECT)
        || props.contains(PropType::BUTTONPAD)
        || keys.contains(Key::BTN_TOOL_FINGER)
        || keys.contains(Key::BTN_TOOL_PEN)
        || keys.contains(Key::BTN_TOUCH)
        || keys.contains(Key::BTN_SOUTH)
        || keys.contains(Key::BTN_TRIGGER)
    {
        return false;
    }

    // A controller can expose a separate mouse interface with no gamepad buttons.
    let name = name.to_ascii_lowercase();
    ![
        "controller",
        "gamepad",
        "joystick",
        "xbox",
        "dualshock",
        "dualsense",
    ]
    .iter()
    .any(|word| name.contains(word))
}

pub(crate) fn open_mouse(path: &Path) -> Result<Option<Device>> {
    // uinput pointers (including keyd) can report BUS_USB. Unlike physical
    // mice, they have no parent device behind their input node in sysfs.
    let Some(name) = path.file_name() else {
        return Ok(None);
    };
    if !Path::new("/sys/class/input")
        .join(name)
        .join("device/device")
        .exists()
    {
        return Ok(None);
    }
    let dev = Device::open(path).context("open input device (check input group access)")?;
    Ok(is_mouse(
        dev.name().unwrap_or_default(),
        dev.input_id().bus_type(),
        dev.supported_keys().unwrap_or_default(),
        dev.supported_relative_axes().unwrap_or_default(),
        dev.properties(),
    )
    .then_some(dev))
}

pub fn find_mice() -> Result<Vec<Device>> {
    let mut mice = Vec::new();
    for path in event_paths(Path::new(INPUT_DIR))? {
        if let Ok(Some(dev)) = open_mouse(&path) {
            mice.push(dev);
        }
    }
    anyhow::ensure!(
        !mice.is_empty(),
        "no accessible physical mouse found (check input group access)"
    );
    Ok(mice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use evdev::AttributeSet;
    use nix::poll::{poll, PollFd, PollFlags};
    use std::os::fd::AsFd;

    #[test]
    fn hotplug_after_empty_start_and_same_number_reconnect() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let watch = watch_inputs(root)?;
        let mut pending = PendingInputs::startup(root)?;
        let mut fds = [PollFd::new(watch.as_fd(), PollFlags::POLLIN)];
        assert!(pending.take_ready(Instant::now()).is_empty());
        assert_eq!(pending.timeout(Instant::now()), PollTimeout::NONE);

        let path = root.join("event12");
        for _ in 0..2 {
            fs::write(&path, [])?;
            assert_eq!(poll(&mut fds, 500u16)?, 1);
            pending.collect(&watch, root)?;
            let deadline = pending.deadline.unwrap();
            assert!(pending
                .take_ready(deadline - Duration::from_millis(1))
                .is_empty());
            assert_eq!(pending.take_ready(deadline), BTreeSet::from([path.clone()]));
            assert_eq!(pending.timeout(deadline), PollTimeout::NONE);
            fs::remove_file(&path)?;
            assert_eq!(poll(&mut fds, PollTimeout::ZERO)?, 0);
        }
        Ok(())
    }

    #[test]
    fn handles_udev_permission_updates_and_move_in_without_duplicates() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join("event3");
        fs::write(&path, [])?;
        fs::write(root.join("mouse0"), [])?;
        fs::write(root.join("event-invalid"), [])?;
        let watch = watch_inputs(root)?;
        let mut pending = PendingInputs::startup(root)?;
        assert_eq!(
            pending.take_ready(Instant::now()),
            BTreeSet::from([path.clone()])
        );

        fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
        pending.collect(&watch, root)?;
        let deadline = pending.deadline.unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o660))?;
        fs::rename(root.join("mouse0"), root.join("event4"))?;
        fs::write(root.join("mice"), [])?;
        pending.collect(&watch, root)?;
        assert_eq!(
            pending.take_ready(deadline),
            BTreeSet::from([path, root.join("event4")])
        );
        assert_eq!(pending.timeout(deadline), PollTimeout::NONE);
        Ok(())
    }

    fn matches_mouse(name: &str, bus: BusType, extra: Option<Key>) -> bool {
        let keys: AttributeSet<_> = [Key::BTN_LEFT, Key::BTN_RIGHT]
            .into_iter()
            .chain(extra)
            .collect();
        let axes: AttributeSet<_> = [RelativeAxisType::REL_X, RelativeAxisType::REL_Y]
            .into_iter()
            .collect();
        is_mouse(name, bus, &keys, &axes, &AttributeSet::new())
    }

    #[test]
    fn accepts_usb_and_bluetooth_mice_without_requiring_a_mouse_name() {
        assert!(matches_mouse(
            "Wireless 2.4G Dongle",
            BusType::BUS_USB,
            None
        ));
        assert!(matches_mouse("MX Master", BusType::BUS_BLUETOOTH, None));
    }

    #[test]
    fn rejects_controller_mouse_interfaces_and_other_pointers() {
        assert!(!matches_mouse(
            "Xbox Wireless Controller Mouse",
            BusType::BUS_BLUETOOTH,
            None
        ));
        assert!(!matches_mouse("Virtual mouse", BusType::BUS_VIRTUAL, None));
        assert!(!matches_mouse(
            "HID",
            BusType::BUS_USB,
            Some(Key::BTN_SOUTH)
        ));
        assert!(!matches_mouse(
            "Touchpad",
            BusType::BUS_USB,
            Some(Key::BTN_TOOL_FINGER)
        ));
    }
}
