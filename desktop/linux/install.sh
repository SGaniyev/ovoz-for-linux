#!/bin/bash
# Installs Ovoz from this folder for the current user. Asks for the password once, to allow access to the keyboard.
set -euo pipefail
cd "$(dirname "$0")"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"

pkill -x ovoz || true
mkdir -p "$DATA/ovoz/Models" "$DATA/applications" "$DATA/icons/hicolor/scalable/apps"
install -m 755 ovoz "$DATA/ovoz/"
install -m 644 Models/* "$DATA/ovoz/Models/"
install -m 644 ovoz.svg "$DATA/icons/hicolor/scalable/apps/"
cat > "$DATA/applications/ovoz.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Ovoz
Comment=Push-to-talk dictation
Exec="$DATA/ovoz/ovoz"
Icon=ovoz
Categories=Utility;Accessibility;
EOF

RULES=/etc/udev/rules.d/70-ovoz.rules
if ! cmp -s 70-ovoz.rules "$RULES"; then
    echo "Ovoz needs permission to notice its key and to paste. Installing $RULES:"
    sudo install -m 644 70-ovoz.rules "$RULES"
    echo uinput | sudo tee /etc/modules-load.d/ovoz.conf > /dev/null
    sudo modprobe uinput || true
    sudo udevadm control --reload
    sudo udevadm trigger --subsystem-match=input --subsystem-match=misc --action=change
fi

command -v parec > /dev/null || command -v arecord > /dev/null ||
    echo "To record the microphone, install parec: the package pulseaudio-utils (on Arch: libpulse)."
echo "Installed: $DATA/ovoz/ovoz (and an entry in the applications menu)"
