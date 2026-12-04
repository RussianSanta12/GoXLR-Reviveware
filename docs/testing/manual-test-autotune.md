# Hands-on test: GoXLR Autotune (Gate 3)

**Who:** the repository owner, on their own PC with the GoXLR connected.
**Time:** about 30 minutes.
**Setup assumed:** the official TC-Helicon GoXLR app and driver are installed and working.

> **Safety:** nothing in this test changes the GoXLR, its driver or its firmware.
> - The tool only *listens* to the GoXLR's "Chat Mic" recording device, like Discord or OBS would.
> - `export-profile` writes a **new** mic profile file next to your others. It never overwrites one.
> - Only you load profiles, in the official app. Step 1 makes sure you can always go back.
> - **Do not** install or run the GoXLR Utility during this test. **Do not** run `apply --yes`.

Tick each box in the PR's "Gate 3" section as you go. If a step fails, copy what you saw into the PR.

All commands run in PowerShell from the repository folder (`F:\xlr reviveware`). For short, the commands below
use `$t`, which you set once:

```powershell
$t = ".\target\release\goxlr-autotune.exe"
```

## 0. Before you start
- [ ] The GoXLR app is open and your mic works (talk and check the mic meter moves).
- [ ] Keep the **Mic fader** where you normally have it, and don't move it during the test. The measurements
      are taken after it.

## 1. Save your current settings (your undo button)
- [ ] In the GoXLR app's **Mic** page, save your current mic profile as `before-autotune`.
- [ ] Check it's listed:
```powershell
& $t list-profiles
```

## 2. Build and configure
```powershell
cargo build --release
& $t init-config --force
```
- [ ] The build finishes with no errors. `--force` replaces the old config with the new defaults (louder target,
      new tone presets, longer reading time, typing step).
- [ ] Optional: `notepad autotune.toml`. You don't need to change anything: the GoXLR "Chat Mic" is picked
      automatically. If you have a GoXLR **Mini**, set `model = "mini"`.

## 3. Record the "before" sample (your current sound)
With `before-autotune` loaded exactly as you normally use it:
```powershell
& $t record --out-dir compare\before
```
- [ ] The first line says `Recording from: Chat Mic (... TC-HELICON GoXLR)`.
- [ ] Step 1: stay silent for 5 seconds.
- [ ] Step 2: read the lines at your normal streaming volume, at your own pace. Press **Enter** when you've finished.
      You can't stop before 15 seconds, and it stops by itself at 90 seconds.
- [ ] Step 3: type normally for 8 seconds **without talking** (into Notepad or anywhere).

## 4. Make the mic "raw" and calibrate
On the Mic page: turn the **noise gate off**, the **compressor off** (or ratio 1:1), set every **EQ** band to 0,
and set the **de-esser** to 0. Turn the **effects (FX)** off too. Leave the mic **gain** alone.
(The tool measures your voice as it really is; anything left on would skew the suggestion. For example, a
de-esser left on makes your "s" sounds measure softer, so the suggested de-esser would be too low.)
```powershell
& $t calibrate
```
- [ ] It records the same three steps, then prints **Measurements** and **Suggested settings**.
- [ ] Sanity checks:
  - [ ] "Background noise" is lower (more negative) than the "quiet" speech level.
  - [ ] The "Keyboard" line says **audible** if your keyboard is loud.
  - [ ] "Voice pitch" is roughly right for your voice.
- [ ] If the notes say to **raise the mic gain**, raise it by about that much on the Mic page, then run
      `& $t calibrate` again. (This is the main fix for sounding quiet.)

## 5. Import the suggestion as a new mic profile
This is the command that turns the suggestion into a GoXLR mic profile:
```powershell
& $t export-profile --base "before-autotune" --name "Autotune"
```
- [ ] It prints `Created the mic profile "Autotune"` and the file path, in your `Documents\GoXLR\MicProfiles` folder.
- [ ] In the GoXLR app's **Mic** page, load the profile **Autotune**. If it isn't listed, restart the GoXLR app.
- [ ] The values shown in the app match the printed suggestion: gate, compressor, EQ and de-esser.
- [ ] If the app refuses the profile or shows strange values, load `before-autotune` again and write down what
      happened. You can delete the `Autotune` file from that folder safely.

The new profile starts as a copy of `before-autotune`. Only the gate, compressor, EQ and de-esser are changed,
so your mic type and gain carry over. Running it again with the same `--name` is refused; pick a new name,
such as `Autotune 2`.

## 6. Record the "after" sample
With **Autotune** loaded:
```powershell
& $t record --out-dir compare\after
```
- [ ] Read and type the same way as in step 3.

## 7. Compare before and after
```powershell
& $t compare
```
- [ ] A table shows each measure before and after. Below it, each target is marked `[OK  ]`, `[MISS]`, or `[SAME]` (tone only):
      loudness, not quieter than before, no clipping, keyboard hidden while silent, tone closer to target.
- [ ] Listen to `compare\before\voice.wav` and `compare\after\voice.wav` yourself. Do your ears agree with the table?
- [ ] **Ask Claude to review:** say "the before/after recordings are ready". Claude can't *hear* audio, but
      it runs the same measurements on the files in `compare\` and `calibration\`, and judges how accurate the
      suggestion was against what you heard.

## 8. Variations (pick at least two)
- [ ] **Tone:** run `& $t analyse --tone bright`, then `--tone warm`. Brighter should raise the 4k/8k/16k bands,
      warmer the 125/250 bands. Export one you like with a new `--name`, and compare it.
- [ ] **Keyboard:** in `calibration`, run `& $t analyse` with and without `typing.wav` (rename it to hide it).
      With it, the gate threshold and attenuation should be higher.
- [ ] **Noise:** turn on a fan and run `& $t calibrate` again. The gate threshold should go **up**.
- [ ] **Strength:** set `strength = 0.2` under `[eq]` in `autotune.toml` and run `& $t analyse`. The EQ numbers
      should get **smaller**.

## 9. Dry-run apply (sends nothing)
```powershell
& $t apply --serial TEST
```
- [ ] It prints `SetGate...`, `SetCompressor...`, `SetEq...` and `SetDeeser` lines, then `Nothing was sent`.

## 10. Put everything back (or keep the new profile)
- [ ] Load whichever profile you prefer: `before-autotune` or `Autotune`.
- [ ] Your mic works in Discord or OBS as before.
- [ ] The `calibration` and `compare` folders hold your voice recordings. They're never committed; delete them
      when you're done reviewing.

## Report
In the PR, write:
- Which variations you ran, and what changed.
- The `compare` table (copy and paste it), and whether it matched what you and others heard.
- Any errors, crashes or confusing messages (copy the text).
