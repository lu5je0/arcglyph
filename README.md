# ArcGlyph

ArcGlyph is a global mouse gesture tool for Wayland on KDE Plasma and GNOME.
Use gestures across applications or set up app-specific bindings.

Hold the **right mouse button**, draw a gesture, then release. ArcGlyph shows
the trail as you draw and sends the matching shortcut to the focused app.

ArcGlyph detects physical mice at startup and when they reconnect. You can
unplug the last mouse and connect another without restarting ArcGlyph. Virtual
pointers such as keyd and recognized game controller interfaces are skipped.

![ArcGlyph preferences showing browser gestures and the New tab gesture editor](assets/screenshots/gesture-groups.png)

[简体中文界面](assets/screenshots/gesture-groups-zh.png) · [Set up a gesture](#set-up-a-gesture)

![ArcGlyph mouse gestures for Back and Forward in a Chrome Guest window on GNOME Wayland](assets/screenshots/chrome-gestures.gif)

*In Chrome Guest mode on GNOME Wayland, drag left to go back and right to go forward.*

![ArcGlyph gestures opening and closing a tab in a Chrome Guest window](assets/screenshots/chrome-tab-gestures.gif)

*Draw ↗ then ↘ to open a new tab, or ↓ then → to close the active tab.*

## Quick start

ArcGlyph needs a Wayland compositor that loads [libinput Lua plugins](https://wayland.freedesktop.org/libinput/doc/latest/lua-plugins.html).
Check plugin support in your compositor before installing. To build from this repository,
install Rust 1.100 or newer and your distribution's development packages for
D-Bus, Wayland, libxkbcommon (including X11 support), X11/XCB, Fontconfig,
FreeType, and udev, along with `pkg-config`. The preferences interface
uses [GPUI Kit](https://gpui-kit.com).

```sh
cargo build --release --locked
./setup-perms.sh
```

The setup script installs the libinput filter and configures access to the input devices and `/dev/uinput`.
Sign out and back in so the new group membership takes effect, then run
`./target/release/arcglyph` as your regular user.

### Nix and NixOS

Build with `nix build github:lu5je0/arcglyph`, or install in your Nix profile
with `nix profile add github:lu5je0/arcglyph`. On Linux distributions other than
NixOS, configure device access with `./setup-perms.sh` from this repository.

Nix builds from source by default. On x86_64 Linux with glibc 2.39 or newer,
`nix build .#prebuilt` downloads the pinned GitHub Release binary and verifies
its SHA-256.

Nix caches crate sources individually using `Cargo.lock` and stores compiled
dependencies as a separate group. Changes to application code or the release
number reuse both caches. To keep them across garbage collection, run the
following commands and keep the resulting links.

```sh
nix build .#arcglyph-crates -o result-crates
nix build .#arcglyph-deps -o result-deps
```

For local development, `nix develop -c cargo build --locked` keeps incremental
artifacts in `target/debug`. Run `nix develop -c cargo test --locked` to test.

On NixOS, add ArcGlyph to your system flake's inputs:

```nix
inputs.arcglyph = {
  url = "github:lu5je0/arcglyph";
  inputs.nixpkgs.follows = "nixpkgs";
};
```

Include the module and grant device access to your login account:

```nix
# In the modules list passed to nixpkgs.lib.nixosSystem:
[
  inputs.arcglyph.nixosModules.default
  {
    programs.arcglyph = {
      enable = true;
      users = [ "alice" ];
      autostart = true;
    };
  }
]
```

The module installs ArcGlyph and its libinput filter, enables `uinput`, and adds the listed users to
the `input` and `uinput` groups. Sign out and back in after rebuilding to apply
group membership. With `programs.arcglyph.autostart` enabled, the module starts
ArcGlyph for those users at Wayland login. ArcGlyph removes its older generated
login entry when the system service takes over. When the module leaves login
startup unmanaged, use **Start at login** in ArcGlyph to configure it.

### Mouse input on GNOME and KDE Plasma

Run `arcglyph` without any input mode flags. ArcGlyph observes physical mice
without grabbing them. The desktop handles motion, scrolling and other buttons
directly. The [libinput filter](packaging/libinput/80-arcglyph.lua) suppresses
only the physical right button while a matching relay is connected. ArcGlyph
replays ordinary right clicks through the relay. When ArcGlyph exits, the
filter lets the original right button through again.

The NixOS module, Debian package and setup script install the filter. For a
standalone binary or Nix profile, install the matching release's
`80-arcglyph.lua` in `/etc/libinput/plugins/`. Sign out and back in after
installing or updating the filter. If the compositor does not load it, native
right clicks still work but context menus can open during gestures.

Mice with identical bus, vendor, product and name share a filter identity.
Run `lua5.4 tests/libinput.lua` to test the filter without accessing input devices.

### GNOME Shell extension

Enable the bundled **Arcglyph Helper** extension so ArcGlyph can identify windows
and draw gesture trails on GNOME. Use `./target/release/arcglyph` in place of
`arcglyph` if you built from source.

```sh
arcglyph --install-gnome-extension
```

Sign out and back in after installing the extension, then enable it.

```sh
gnome-extensions enable arcglyph@lu5je0.github.io
```

The GNOME tray icon uses the [AppIndicator support extension](https://extensions.gnome.org/extension/615/appindicator-support/).
KDE Plasma uses KWin's scripting API for window detection.

## Set up a gesture

1. **Choose or create a group.** Click **+** next to **Gesture groups** to add
   one. Click the app list below the group name to rename the group or change
   its associated apps. You can type an app ID or use
   **Pick window**, then click the target window. On GNOME you have eight seconds
   to pick a window. A group with an empty app list applies to all apps.
2. **Choose or add a gesture.** Select a row to edit it in the details pane, or
   click **Add gesture**. Click **Redraw**, hold the **left mouse button** in
   the drawing area, and release when finished. Use **Directions** to edit the
   sequence one direction at a time. Click the play icon to preview the stroke
   without sending the shortcut.
3. **Assign a shortcut.** Click **Record** and press the shortcut you want the
   gesture to send. You can also click the keycaps to edit the key names.
   Enter an **Action name** so you can recognize the gesture in the list.
4. **Save and try it.** Click **Save config**, focus one of the associated apps,
   and draw the gesture with the **right mouse button**. For example, draw ↗
   followed by ↘ to open a new tab if the shortcut is set to **Ctrl+T**.

Right-click a group and choose **Copy group** to duplicate its apps and gestures.
Each gesture has its own enable switch. Its row shows whether that individual
gesture is enabled or paused. Use the switch beside the group title to control
the whole group.

## App settings

![ArcGlyph app settings showing the global switch, login and tray options, and Quit ArcGlyph](assets/screenshots/app-settings.png)

[简体中文设置页](assets/screenshots/app-settings-zh.png)

- **Global gesture switch** pauses recognition across all groups and preserves
  their individual settings.
- **Start at login** starts ArcGlyph with the desktop session. **Show tray icon**
  controls whether its icon appears in the system tray.
- **Language** switches between English and Simplified Chinese. The page also
  shows the active configuration file.
- **Quit ArcGlyph** closes the app and stops background recognition. Closing the
  preferences window leaves ArcGlyph running in the background. Launch ArcGlyph
  again or use **Preferences…** in the tray to reopen it.

## Gesture matching

Direction sequences use the number pad layout.

```text
  7 8 9     ↖ ↑ ↗
  4 . 6  =  ← . →
  1 2 3     ↙ ↓ ↘
```

For example, `26` means down then right, and `93` means up-right then down-right.
ArcGlyph tries the eight-direction match first, then the four-direction result
and nearby directions. A straight up-then-down stroke (`82`) can therefore
trigger `93` when no closer enabled binding applies. If equally close bindings
in the same scope send different shortcuts, ArcGlyph skips the ambiguous match.

ArcGlyph passes regular right-clicks through when the focused window is full
screen, the pointer is outside it, or the app has no applicable gestures.

## YAML configuration

Set `ARCGLYPH_CONFIG` to use a specific file. Otherwise, ArcGlyph uses
`~/.dotfiles/arcglyph/arcglyph.yaml` when that directory exists, or
`${XDG_CONFIG_HOME:-$HOME/.config}/arcglyph/arcglyph.yaml`.

```yaml
enabled: true
hide_tray: false
lang: en
groups:
  - name: Browser
    enabled: true
    apps: [google-chrome, chromium, microsoft-edge, firefox]
    gestures:
      - { label: Back, pattern: "4", keys: [LEFTALT, LEFT] }
      - { label: New tab, pattern: "93", keys: [LEFTCTRL, T] }
```

- `enabled` controls the global switch. Groups and gestures can each have their
  own `enabled` flag, which defaults to `true`.
- `apps` contains case-insensitive app ID substrings. An app-specific binding
  takes priority over a global binding for the same recognized pattern.
- `pattern` is the quoted direction sequence. `keys` contains evdev key names
  pressed together as a shortcut.
- `lang` is `en` or `zh`. `hide_tray: true` hides the tray icon.

ArcGlyph reloads the configuration when you save it in the editor or edit it on
disk.
