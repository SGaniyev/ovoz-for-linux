# Ovoz for Windows and Linux

Push-to-talk dictation for Windows and Linux: hold a key, speak, and the text is typed at the cursor of whatever app you are in. Everything runs on your PC. It works offline, and your voice is never uploaded or saved to disk.

*Ovoz* means "voice" in Uzbek. It understands Uzbek (Latin, the new alphabet and Cyrillic), Uzbek mixed with Russian, Russian and English.

This is a port of [Ovoz for macOS](https://github.com/BotirMuzaffariy/ovoz-for-mac) by Botir Muzaffariy. The recognition library and models are the same. The app itself is written in Rust, because the original is built on macOS frameworks. The port is in the [`desktop`](desktop) folder; the original's code and [README](README-macos.md) are kept next to it, unchanged.

## Install on Windows

You need Windows 10 or 11 (64-bit), [Git](https://git-scm.com) and [Rust](https://rustup.rs). Visual Studio is not needed with the GNU toolchain:

```powershell
winget install Rustlang.Rustup
rustup default stable-x86_64-pc-windows-gnu
```

Then:

```powershell
git clone https://github.com/SGaniyev/ovoz-for-windows.git
cd ovoz-for-windows\desktop
powershell -ExecutionPolicy Bypass -File build.ps1
```

The script downloads [tinyasr](https://github.com/dkaraush/tinyasr) and its models (about 70 MB), builds the app, installs it to `%LOCALAPPDATA%\Programs\Ovoz` and adds **Ovoz** to the Start menu. With `-NoInstall` it only builds `desktop\dist\Ovoz`. That folder works on any 64-bit PC: copy it and start `Ovoz.exe`.

## Install on Linux

You need a 64-bit desktop with X11, or Wayland with XWayland (every usual desktop has it). On Debian and Ubuntu:

```bash
sudo apt install git build-essential pulseaudio-utils fontconfig
curl https://sh.rustup.rs -sSf | sh    # Rust, if you do not have it

git clone https://github.com/SGaniyev/ovoz-for-windows.git
cd ovoz-for-windows/desktop
./build.sh
```

The script downloads [tinyasr](https://github.com/dkaraush/tinyasr) and its models (about 70 MB), builds the app, installs it to `~/.local/share/ovoz` and adds **Ovoz** to the applications menu. With `--no-install` it only builds `desktop/dist/ovoz`. That folder can be copied to a similar computer: run `install.sh` in it.

The script asks for your password once, to install a [udev rule](desktop/linux/70-ovoz.rules). It lets Ovoz notice its key in any app, and paste. Note that it gives the same access to every program you run.

## Usage

Put the cursor where you want the text and use the **right Alt** key on Windows, or the **right Ctrl** key on Linux:

| Action | Result |
|---|---|
| Hold and speak | Dictation ends when you release the key |
| Double-tap | Starts hands-free dictation |
| Press once after that | Ends hands-free dictation |
| `Esc` | Stops dictation |
| Single short tap | Does nothing |

One dictation can last up to 5 minutes. Shortcuts with the dictation key, and AltGr letters, keep working.

Click the speech bubble near the clock for the menu. On Windows it may be behind the `^` arrow. GNOME shows it only with the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/), which Ubuntu has.

| Menu item | Meaning |
|---|---|
| Tugma: O'ng Alt, O'ng Ctrl, F9 | The dictation key |
| Jonli yozish | Type live, while you speak (default) |
| Gapirib bo'lgach yozish | Type after you finish speaking. Uses much less CPU |
| O'zbekcha, Özbekça, Ўзбекча, Русский, English… | Spoken language and alphabet |
| Windows (Kompyuter) yonganda ishga tushsin | Start with the computer. Off at first |
| Chiqish | Quit |

### Good to know

- If no text field has the focus, nothing is typed. The text is copied to the clipboard: press `Ctrl+V` where you want it.
- Some apps do not say whether a text field has the focus. There the text is pasted once, when you finish, and your clipboard is put back.
- While text is being typed live, dictation stops if you type or click.
- **Wayland** does not let an app type any text into another one. There the text is shown at the bottom of the screen while you speak, and pasted when you finish. On X11 and Windows it is typed live.
- On Linux, apps that do not support the accessibility service (AT-SPI) also get the text at the end.
- Windows does not let Ovoz see keys or type in apps that run as administrator, unless Ovoz runs as administrator too.
- If the microphone does not open on Windows, allow it in Settings → Privacy & security → Microphone → "Let desktop apps access your microphone".

## Uninstall

**Windows:** quit Ovoz from its menu (turn off "Windows yonganda ishga tushsin" first), then delete `%LOCALAPPDATA%\Programs\Ovoz` and the Start menu shortcut. The settings are in the registry under `HKEY_CURRENT_USER\Software\Ovoz`.

**Linux:** quit Ovoz in the same way, then:

```bash
rm -r ~/.local/share/ovoz ~/.local/share/applications/ovoz.desktop ~/.config/ovoz
sudo rm /etc/udev/rules.d/70-ovoz.rules /etc/modules-load.d/ovoz.conf
```

## Development

In the `desktop` folder:

```bash
cargo test --release

# Transcribe audio files (on Linux with ffmpeg)
target/release/ovoz-cli Models uz-Latn recording.wav
target/release/ovoz-cli --live Models uz-Latn recording.wav

# A Windows app that hears a file instead of the microphone
cargo build --release --features test-audio
```

- `desktop/src`: recognition, alphabets, hotkey and delivery logic
- `desktop/src/app`: the tray app, with its parts for `windows` and `linux`
- `desktop/src/bin/ovoz-cli.rs`: command-line tool for testing with files

## License

[GPL-3.0](LICENSE), as the original app and the [tinyasr](https://github.com/dkaraush/tinyasr) library and models. The Uzbek model was trained in collaboration with [kotib.ai](https://kotib.ai/). Voice activity detection uses [Silero VAD](https://github.com/snakers4/silero-vad).
