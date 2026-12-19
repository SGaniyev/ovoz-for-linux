# Ovoz for Windows

Push-to-talk dictation for Windows: hold a key, speak, and the text is typed at the cursor of whatever app you are in. Everything runs on your PC. It works offline, and your voice is never uploaded or saved to disk.

*Ovoz* means "voice" in Uzbek. It understands Uzbek (Latin, the new alphabet and Cyrillic), Uzbek mixed with Russian, Russian and English.

This is a Windows port of [Ovoz for macOS](https://github.com/BotirMuzaffariy/ovoz-for-mac) by Botir Muzaffariy. The recognition library and models are the same. The app itself is written in Rust, because the original is built on macOS frameworks. The port is in the [`windows`](windows) folder; the original's code and [README](README-macos.md) are kept next to it, unchanged.

## Build and install

You need Windows 10 or 11 (64-bit), [Git](https://git-scm.com) and [Rust](https://rustup.rs). Visual Studio is not needed with the GNU toolchain:

```powershell
winget install Rustlang.Rustup
rustup default stable-x86_64-pc-windows-gnu
```

Then:

```powershell
git clone https://github.com/SGaniyev/ovoz-for-windows.git
cd ovoz-for-windows\windows
powershell -ExecutionPolicy Bypass -File build.ps1
```

The script downloads [tinyasr](https://github.com/dkaraush/tinyasr) and its models (about 70 MB), builds the app, installs it to `%LOCALAPPDATA%\Programs\Ovoz` and adds **Ovoz** to the Start menu. With `-NoInstall` it only builds `windows\dist\Ovoz`. That folder works on any 64-bit PC: copy it and start `Ovoz.exe`.

## Usage

Put the cursor where you want the text and use the **right Alt** key:

| Action | Result |
|---|---|
| Hold and speak | Dictation ends when you release the key |
| Double-tap | Starts hands-free dictation |
| Press once after that | Ends hands-free dictation |
| `Esc` | Stops dictation |
| Single short tap | Does nothing |

One dictation can last up to 5 minutes. Shortcuts with the right Alt, and AltGr letters, keep working.

Click the speech bubble near the clock for the menu (it may be behind the `^` arrow):

| Menu item | Meaning |
|---|---|
| Tugma: O'ng Alt, O'ng Ctrl, F9 | The dictation key |
| Jonli yozish | Type live, while you speak (default) |
| Gapirib bo'lgach yozish | Type after you finish speaking. Uses much less CPU |
| O'zbekcha, Özbekça, Ўзбекча, Русский, English… | Spoken language and alphabet |
| Windows yonganda ishga tushsin | Start with Windows. Off at first |
| Chiqish | Quit |

### Good to know

- If no text field has the focus, nothing is typed. The text is copied to the clipboard: press `Ctrl+V` where you want it.
- Some apps do not say whether a text field has the focus. There the text is pasted once, when you finish, and your clipboard is put back.
- While text is being typed live, dictation stops if you type or click.
- Windows does not let Ovoz see keys or type in apps that run as administrator, unless Ovoz runs as administrator too.
- If the microphone does not open, allow it in Settings → Privacy & security → Microphone → "Let desktop apps access your microphone".

## Uninstall

Quit Ovoz from its menu (turn off "Windows yonganda ishga tushsin" first), then delete `%LOCALAPPDATA%\Programs\Ovoz` and the Start menu shortcut. The settings are in the registry under `HKEY_CURRENT_USER\Software\Ovoz`.

## Development

In the `windows` folder:

```powershell
cargo test --release

# Transcribe audio files (any format Windows can play)
target\release\ovoz-cli.exe Models uz-Latn recording.wav
target\release\ovoz-cli.exe --live Models uz-Latn recording.wav

# An app that hears a file instead of the microphone
cargo build --release --features test-audio
```

- `windows/src`: recognition, alphabets, hotkey and delivery logic
- `windows/src/app`: the tray app
- `windows/src/bin/ovoz-cli.rs`: command-line tool for testing with files

## License

[GPL-3.0](LICENSE), as the original app and the [tinyasr](https://github.com/dkaraush/tinyasr) library and models. The Uzbek model was trained in collaboration with [kotib.ai](https://kotib.ai/). Voice activity detection uses [Silero VAD](https://github.com/snakers4/silero-vad).
