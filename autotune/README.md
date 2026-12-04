# GoXLR Autotune (prototype)

Records three short samples:
1. 5 s of silence
2. You reading a short, natural script at your own pace (press Enter when you've finished)
3. 8 s of typing

It measures your background noise, voice and keyboard, then suggests mic settings for a GoXLR or GoXLR Mini.
It can save them as a **new mic profile** for the official GoXLR app.

| Setting | How it's chosen |
|---|---|
| **Noise gate** | Opens above your background noise *and* your keyboard clicks, while staying under your quietest speech. Attenuation goes up to 90%+ when typing is audible |
| **Compressor** | Threshold at your typical speaking level, with a ratio based on how much your volume varies. Makeup gain brings you to the target loudness (−14 dBFS) and **gives back any level the EQ cuts take away** |
| **EQ** | Moves your voice part of the way toward a tone preset (`balanced`, `warm`, `bright` or `natural`). It never cuts the band holding your voice's pitch by more than 3 dB, never boosts below your voice, and never boosts bands that are mostly noise |
| **De-esser** | Based on how much harsh "s" energy (5–9 kHz) your voice has, ignoring background hiss |

It also tells you when to raise the mic gain, and warns about mains hum, clipping, and noise or keyboard clicks
that are too close to your voice.

## Safety

- `devices`, `record`, `analyse`, `calibrate`, `list-profiles` and `compare` **never change anything**. They only
  read from a Windows recording device (the official app keeps using it normally) or from files.
- `export-profile` writes a **new** `.goxlrMicProfile` file. It never overwrites an existing profile, and it
  checks that the file reads back correctly before saving it. You load it yourself in the GoXLR app.
- `apply` only prints, unless you add `--yes`. With `--yes` it sends settings to the **GoXLR Utility** only,
  never the official app. Don't run the two apps at the same time.
- Nothing here installs drivers, updates firmware or talks to the USB device.

## Build

You need Rust (https://rustup.rs). From the repository folder, run:

```powershell
cargo build --release
```

The program is then at `target\release\goxlr-autotune.exe`.

## Use

```powershell
.\target\release\goxlr-autotune.exe init-config
.\target\release\goxlr-autotune.exe calibrate
.\target\release\goxlr-autotune.exe export-profile --base "<your current mic profile>" --name "Autotune"
```

Then load **Autotune** on the Mic page of the GoXLR app. To check the result, record with your old and new
profile and compare them:

```powershell
.\target\release\goxlr-autotune.exe record --out-dir compare\before   # old profile loaded
.\target\release\goxlr-autotune.exe record --out-dir compare\after    # new profile loaded
.\target\release\goxlr-autotune.exe compare
```

[docs/testing/manual-test-autotune.md](../docs/testing/manual-test-autotune.md) walks through all of this step by step.

## Commands

| Command | What it does |
|---|---|
| `init-config [--force]` | Writes `autotune.toml` with every default and a comment on each line |
| `devices` | Lists recording devices |
| `record [--out-dir DIR]` | Records `noise.wav`, `voice.wav` and `typing.wav` into a folder (default `calibration`) |
| `analyse [--dir DIR] [--tone T] [--model M] [--out FILE]` | Analyses a recorded folder and saves `suggestion.json` |
| `calibrate [--out-dir DIR]` | `record`, then `analyse` |
| `list-profiles [--dir DIR]` | Lists your mic profiles (`Documents\GoXLR\MicProfiles` is found automatically, including OneDrive) |
| `export-profile --base NAME [--name NEW] [--settings FILE] [--dir DIR]` | Saves the suggestion as a new mic profile, copying everything else from `NAME` |
| `compare [--before DIR] [--after DIR]` | Before/after table, plus whether each target was hit |
| `apply --serial S [--settings FILE] [--yes]` | GoXLR Utility only; a dry run without `--yes` |

`--config FILE` works with every command.

## Configure (`autotune.toml`)

`init-config` writes this file. Delete any line to go back to its default. The main settings:

```toml
# device = "Chat Mic"     # leave commented: the GoXLR Chat Mic is found automatically
noise_seconds = 5.0
voice_min_seconds = 15.0  # Enter can't end the reading before this
voice_max_seconds = 90.0  # reading stops by itself after this
typing_seconds = 8.0      # 0 skips the keyboard step
model = "full"            # or "mini"

[compressor]
target_level_db = -14.0   # typical speaking level to aim for (dBFS); raise toward -12 to sound louder

[eq]
tone = "balanced"         # "balanced", "warm", "bright" or "natural"
strength = 0.5            # 0 = no EQ changes, 1 = fully match the tone

[deesser]
sensitivity = 1.0         # 0 = off, 1.5 = stronger
```

The file also has gate margins, EQ boost and cut limits, and an optional custom `target_curve`.

## Getting an accurate measurement

The GoXLR's "Chat Mic" recording device is **after** the GoXLR's own processing, including the Mic fader.
- For `calibrate`, turn the gate and compressor off and set the EQ flat, so the tool hears your raw voice.
  Keep the Mic fader where it normally is.
- For `compare`, leave each profile fully on. That's the point: it measures what listeners hear.

## Limits of this prototype

- It analyses tone, loudness and noise. It doesn't identify who is speaking.
- The gate can hide typing only while you are silent. Clicks while you talk still come through. Placing the
  keyboard further away and pointing the mic away from it helps more than any setting.
- It assumes the default EQ band frequencies.
- The exported profile adds two settings the official app's own files don't always include (bleep level and
  gate mode), with normal values. If the app ever shows something odd, load your old profile and delete the new file.
