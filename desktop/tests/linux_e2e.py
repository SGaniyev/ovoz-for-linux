#!/usr/bin/env python3
"""Drives the real app in a real X session: a virtual keyboard holds the dictation key, a fake `parec` speaks.

Usage (as a user who may use /dev/uinput): xvfb-run dbus-run-session python3 tests/linux_e2e.py <app dir> <speech.wav>
Needs: openbox, at-spi2-core, python3-gi, gir1.2-gtk-3.0, python3-evdev, ffmpeg, xclip.
"""
import os, subprocess, sys, tempfile, time

app_dir, wav = map(os.path.abspath, sys.argv[1:3])
home = tempfile.mkdtemp()
os.environ.update(XDG_CONFIG_HOME=home, XDG_RUNTIME_DIR=home, PATH=f"{home}:{os.environ['PATH']}")
os.environ.pop("WAYLAND_DISPLAY", None)
# The silence after the speech is part of the file: `-re` slows down only what is read, not what a filter adds.
subprocess.check_call(["ffmpeg", "-v", "error", "-i", wav, "-af", "apad=pad_dur=60", f"{home}/speech.wav"])
with open(f"{home}/parec", "w") as f:
    f.write(f'#!/bin/sh\nexec ffmpeg -v error -re -i "{home}/speech.wav" -f s16le -ac 1 -ar 16000 -flush_packets 1 -\n')
os.chmod(f"{home}/parec", 0o755)
subprocess.Popen(["openbox"], stderr=subprocess.DEVNULL)
time.sleep(1)

import evdev, gi
from evdev import ecodes as e
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, GLib, Gtk

keyboard = evdev.UInput(name="Ovoz test keyboard")
time.sleep(1)
speech = float(subprocess.check_output(
    ["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", wav]))

window = Gtk.Window(title="Ovoz test", default_width=700, default_height=200)
box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
field, button = Gtk.TextView(wrap_mode=Gtk.WrapMode.WORD), Gtk.Button(label="Button")
box.pack_start(field, True, True, 0)
box.pack_start(button, False, False, 0)
window.add(box)
window.show_all()
window.present()
clicks = []
button.connect("clicked", lambda *_: clicks.append(1))


def wait(seconds):
    loop = GLib.MainLoop()
    GLib.timeout_add(int(seconds * 1000), loop.quit)
    loop.run()


def key(code, down):
    keyboard.write(e.EV_KEY, code, int(down))
    keyboard.syn()


def text():
    buffer = field.get_buffer()
    return buffer.get_text(*buffer.get_bounds(), True)


def clear(widget):
    field.get_buffer().set_text("")
    widget.grab_focus()
    wait(0.5)


def clipboard():
    wait(0.3)
    return Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_text()


failures = []


def check(name, passed, details):
    print(("ok    " if passed else "FAILED"), name, "|", details, flush=True)
    if not passed:
        failures.append(name)


def start(**settings):
    os.makedirs(f"{home}/ovoz", exist_ok=True)
    with open(f"{home}/ovoz/settings", "w") as f:
        f.writelines(f"{n}={v}\n" for n, v in settings.items())
    process = subprocess.Popen([f"{app_dir}/ovoz"])
    wait(4)
    window.present()
    wait(0.5)
    return process


def dictate():
    """Returns what is in the field in the middle of the speech."""
    key(e.KEY_RIGHTCTRL, True)
    wait(speech * 0.6)
    middle = text()
    if len(sys.argv) > 3:
        subprocess.run(["import", "-window", "root", f"{sys.argv[3]}/{time.time():.0f}.png"])
    wait(speech * 0.4 + 0.7)
    key(e.KEY_RIGHTCTRL, False)
    wait(3)
    return middle


app = start()
# Other programs of the desktop announce the focus only after the accessibility service has been turned on.
clear(button)
clear(field)
middle = dictate()
live = text()
check("types live", 0 < len(middle) < len(live) and live.endswith(" "), f"{middle!r} -> {live!r}")

clear(field)
key(e.KEY_RIGHTCTRL, True); wait(0.1); key(e.KEY_RIGHTCTRL, False); wait(1)
check("a tap does nothing", text() == "", repr(text()))

clear(field)
key(e.KEY_RIGHTCTRL, True); wait(speech * 0.6); key(e.KEY_F3, True); key(e.KEY_F3, False); wait(0.3)
before = text(); wait(1.5); key(e.KEY_RIGHTCTRL, False); wait(1.5)
check("another key stops it", before == text(), f"{before!r} -> {text()!r}")

clear(button)
dictate()
copied = clipboard()
check("only copies without a text field", text() == "" and not clicks and copied == live.strip(), repr(copied))

app.terminate(); app.wait()

subprocess.run(["xclip", "-selection", "clipboard"], input="ESKI".encode())
app = start(typeAfterSpeaking=1)
clear(field)
middle = dictate()
check("types after speaking", middle == "" and len(text()) > 20 and text().endswith(" "), repr(text()))
check("gives the clipboard back", clipboard() == "ESKI", repr(clipboard()))
app.terminate(); app.wait()

app = start(language="uz-Cyrl")
clear(button)
clear(field)
dictate()
cyrillic = text()
check("types letters that the layout lacks", sum("а" <= c.lower() <= "ҳ" for c in cyrillic) > 20, repr(cyrillic))
app.terminate(); app.wait()
sys.exit(bool(failures))
