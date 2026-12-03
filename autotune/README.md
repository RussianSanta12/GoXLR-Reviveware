# GoXLR Autotune (prototype)

Records about 25 seconds of you (5 s of silence, then 20 s of reading a short script). It measures your
background noise and voice, then suggests mic settings for a GoXLR or GoXLR Mini:

| Setting | How it's chosen |
|---|---|
| **Noise gate** | Opens a few dB above your loudest background noise, while staying under your quietest speech |
| **Compressor** | Threshold at your typical speaking level. The ratio depends on how much your volume varies. Makeup gain brings you to the target level without clipping |
| **EQ** | Compares your voice's tone with a target "broadcast voice" curve and corrects part of the difference. It never boosts below your voice's pitch |
| **De-esser** | Based on how much harsh "s" energy (5–9 kHz) your voice has |

It also warns you about mains hum, a mic gain that's too low or clipping, and noise that's too close to your voice.

## Safety

- `devices`, `record`, `analyse` and `calibrate` **never change anything** on your GoXLR. They only read
  from a Windows recording device, which the official app keeps using normally.
- `apply` prints what it *would* send. It only sends with `--yes`, and only to the **GoXLR Utility**
  (the open-source app), never the official TC-Helicon app. Don't run the two apps at the same time.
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
.\target\release\goxlr-autotune.exe devices
.\target\release\goxlr-autotune.exe calibrate
```

`calibrate` saves `calibration\noise.wav`, `calibration\voice.wav` and `calibration\suggestion.json`,
then prints the suggested settings. Enter them in the Mic section of your GoXLR app.

Other commands:
- `record`: only records.
- `analyse --noise a.wav --voice b.wav`: analyses existing recordings.
- `apply --serial <SERIAL>`: dry run. Add `--yes` to send to the GoXLR Utility.

## Configure (`autotune.toml`)

`init-config` writes this file with every default and a comment on each line. Delete any line to go back to its default. Main settings:

```toml
# Part of the recording device name, from `goxlr-autotune devices`.
# Remove the # to record the GoXLR's Chat Mic channel; while commented, the Windows default is used.
# device = "Chat Mic"
noise_seconds = 5.0      # 1–60
voice_seconds = 20.0     # 5–120
model = "full"           # "full" (10-band EQ) or "mini" (6-band EQ)
daemon_url = "http://localhost:14564"   # GoXLR Utility, used by `apply` only

[gate]
margin_db = 6.0          # how far above background noise the gate opens
min_speech_gap_db = 6.0  # warn when quiet speech is closer than this to the noise

[compressor]
target_level_db = -18.0  # typical speaking level to aim for (dBFS)
peak_ceiling_db = -3.0   # keep loud speech below this (dBFS)

[eq]
strength = 0.5           # 0 = no EQ changes, 1 = fully match the target curve
max_boost_db = 6.0       # 0–9
max_cut_db = 9.0         # 0–9
# Target tone, [frequency Hz, dB relative to 1 kHz]. Raise the 2k/4k points for a brighter voice,
# or the 125/250 points for a warmer one.
target_curve = [[31.0, -30.0], [63.0, -20.0], [125.0, -8.0], [250.0, -2.0], [500.0, 0.0],
                [1000.0, 0.0], [2000.0, -4.0], [4000.0, -8.0], [8000.0, -13.0], [16000.0, -24.0]]

[deesser]
sensitivity = 1.0        # 0 turns the de-esser suggestion off; 1.5 is more aggressive
max_percent = 70
```

## Getting an accurate measurement

The GoXLR's "Chat Mic" recording device is **after** the GoXLR's own processing. If your current gate,
compressor or EQ is on while recording, the tool measures the already-processed sound. For the best result:

1. Save your current mic profile in the GoXLR app so you can go back to it.
2. Turn the noise gate and compressor **off**, and set the EQ flat (all 0 dB).
3. Run `calibrate`, then enter the suggested values and save them as a new profile.

## Limits of this prototype

- It analyses tone and loudness. It doesn't identify who is speaking.
- Levels are measured on the recording device. Changing the mic gain afterwards shifts them, so re-run it
  after any gain change.
- It assumes the default EQ band frequencies.

## All command options

Run `goxlr-autotune <command> --help` for the full list. The useful ones:
- `--config <file>`: use a different config file. This works with every command.
- `init-config --force`: overwrite an existing config file.
- `record --out-dir <folder>` and `calibrate --out-dir <folder>`: where the recordings go.
- `analyse --noise <wav> --voice <wav> --model full|mini --out <json>`: analyse other recordings.
- `apply --settings <json> --serial <serial> [--yes]`: dry run by default.
