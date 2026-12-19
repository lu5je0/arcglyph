#!/usr/bin/env bash
# One-time setup so `arcglyph` can run as your normal user (no sudo).
# - adds you to the `input` group (needed to read /dev/input/event*)
# - installs a udev rule that gives /dev/uinput group=input,mode=0660
set -euo pipefail

RULE=/etc/udev/rules.d/60-arcglyph-uinput.rules
CONTENT='KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"'

echo "==> installing the libinput right-button filter"
sudo install -Dm644 "$(dirname "$0")/packaging/libinput/80-arcglyph.lua" \
    /etc/libinput/plugins/80-arcglyph.lua

echo "==> installing udev rule at $RULE"
echo "$CONTENT" | sudo tee "$RULE" > /dev/null
sudo udevadm control --reload
sudo udevadm trigger

echo "==> adding $USER to the input group"
sudo usermod -aG input "$USER"

echo
echo "Done. Log out and back in to load the libinput plugin and apply the group change."
echo "Then run:  $(dirname "$0")/target/release/arcglyph"
