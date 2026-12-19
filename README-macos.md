# Ovoz

Push-to-talk dictation for macOS: hold a key, speak, and the text is typed at the cursor of whatever app you are in. Everything runs on your Mac. It works offline, and your voice is never uploaded or saved to disk.

*Ovoz* means "voice" in Uzbek.

## Download

For a Mac with Apple Silicon (M1 or newer) and macOS 14 or later. Nothing else to install: the speech models are inside the app.

1. Download **[Ovoz.zip](https://github.com/BotirMuzaffariy/ovoz-for-mac/releases/latest/download/Ovoz.zip)** and open it to unpack.
2. Move **Ovoz** to your **Applications** folder.
3. Open it. macOS will say that it cannot verify the app, because it is not notarized by Apple. Close the message, go to System Settings → Privacy & Security, scroll down and click **Open Anyway**. This is needed only once per version.
4. Grant the [permissions](#permissions) below.

When you update to a new version, you may have to turn Accessibility off and on again for Ovoz.

## Features

- **Live typing:** words appear while you speak. You can also switch to typing the text once you finish.
- **Languages:**
  - Uzbek: Latin (`o' g' sh ch`), the new alphabet (`ö ğ ş ç`) and Cyrillic
  - Uzbek mixed with Russian
  - Russian
  - English
- Adds punctuation and capital letters.
- Lives in the menu bar. The microphone is on only while you dictate.

## Permissions

The app needs two permissions on first launch:

1. **Microphone:** allow it in the dialog that appears.
2. **Accessibility:** turn on **Ovoz** in System Settings → Privacy & Security → Accessibility. It is needed to notice the hotkey and to type the text.

When everything is ready, "Ovoz tayyor" ("Ovoz is ready") appears at the bottom of the screen.

## Usage

Put the cursor where you want the text and use the **right Option (⌥)** key:

| Action | Result |
|---|---|
| Hold and speak | Dictation ends when you release the key |
| Double-tap | Starts hands-free dictation |
| Press once after that | Ends hands-free dictation |
| `Esc` | Stops dictation |
| Single short tap | Does nothing |

One dictation can last up to 5 minutes.

### Menu

Click the speech bubble in the menu bar. The menu is in Uzbek:

| Menu item | Meaning |
|---|---|
| Jonli yozish | Type live, while you speak (default) |
| Gapirib bo'lgach yozish | Type after you finish speaking. Uses much less CPU |
| O'zbekcha, Özbekça, Ўзбекча, Русский, English… | Spoken language and alphabet |
| Mac yonganda ishga tushsin | Launch at login. Turned on at first launch |
| Chiqish | Quit |

The icon is red while the app is listening.

### Good to know

- In live mode the app keeps correcting the latest words, so it is normal to see the end of the text being retyped.
- If no text field has the focus, nothing is typed, so your words cannot trigger keyboard shortcuts. The text appears at the bottom of the screen and is copied to the clipboard at the end. Press `⌘V` where you want it.
- Some apps do not tell macOS whether a text field has the focus. There the text is pasted once, when you finish.
- While text is being typed live, dictation stops if you type or click. Otherwise a correction could delete your own text. If another app comes to the front, typing stops and the whole text is copied to the clipboard at the end.
- After you release the key, give the last words about half a second to appear.
- Autocorrect in some apps may garble live text. Use the other mode there.

## Accuracy

On 23 Uzbek recordings (285 seconds) from [FLEURS](https://huggingface.co/datasets/google/fleurs), about 10% of the words differed from the reference text, in both modes. This is a small test. See the tinyasr page for broader benchmarks.

## Build from source

If you would rather build the app yourself, you need macOS 14 or later, Xcode (Swift 6) and [Homebrew](https://brew.sh). Tested on Apple Silicon (M1 Pro).

```bash
brew install rustup
"$(brew --prefix rustup)/bin/rustup" default stable

mkdir ovoz && cd ovoz
git clone https://github.com/BotirMuzaffariy/ovoz-for-mac.git
cd ovoz-for-mac
./build.sh
open ~/Applications/Ovoz.app
```

`build.sh` downloads the [tinyasr](https://github.com/dkaraush/tinyasr) speech recognition library and its models (about 70 MB) into a `tinyasr` folder next to this one, builds the app and installs it to `~/Applications`.

> Without an "Apple Development" certificate on your Mac, you may have to grant Accessibility again each time you rebuild the app.

## Development

```bash
swift test    # run ./build.sh once first

# Transcribe an audio file
.build/release/ovoz-cli Models uz-Latn recording.wav
.build/release/ovoz-cli --live Models uz-Latn recording.wav
```

- `Sources/OvozCore`: recognition, alphabets, hotkey logic
- `Sources/Ovoz`: the menu bar app
- `Sources/ovoz-cli`: command-line tool for testing with files

## License

[GPL-3.0](LICENSE), because the app uses the GPL-3.0 licensed [tinyasr](https://github.com/dkaraush/tinyasr) library and models. The Uzbek model was trained in collaboration with [kotib.ai](https://kotib.ai/). Voice activity detection uses [Silero VAD](https://github.com/snakers4/silero-vad).
