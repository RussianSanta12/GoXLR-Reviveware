# Hands-on test: GoXLR Autotune (Gate 3)

**Who:** the repository owner, on their own PC with the GoXLR connected.
**Time:** about 20 minutes.
**Setup assumed:** the official TC-Helicon GoXLR app and driver are installed and working.

> **Safety:** nothing in this test changes the GoXLR, its driver or its firmware. The tool only *listens* to a
> Windows recording device, exactly like Discord or OBS would. The only changes you make are in the
> official app, by hand, and step 1 saves a copy so you can undo them.
> **Do not** install or run the GoXLR Utility during this test. **Do not** run `apply --yes`.

Tick each box in the PR's "Gate 3" section as you go. If a step fails, write down what you saw.

## 0. Before you start
- [ ] The GoXLR app is open and your mic works (talk and check the mic meter moves).
- [ ] Open PowerShell in the repository folder (`F:\xlr reviveware`).

## 1. Save your current settings (your undo button)
- [ ] In the GoXLR app, go to **Mic** and **save your current mic profile** under a new name, for example
      `before-autotune`. Do the same for your main profile (**Profile → Save As**).
- [ ] Check both appear in the profile lists.

## 2. Build
```powershell
cargo build --release
```
- [ ] It finishes with `Finished` and no errors.

## 3. Find your mic
```powershell
.\target\release\goxlr-autotune.exe devices
```
- [ ] The list includes `Chat Mic (... TC-HELICON GoXLR)`.
- [ ] Your mic still works normally in the GoXLR app.

## 4. Configure
```powershell
.\target\release\goxlr-autotune.exe init-config
notepad autotune.toml
```
- [ ] Find the line `# device = "Chat Mic"` and delete the `#` at the start. If you have a GoXLR **Mini**, change `model = "full"` to `model = "mini"`. Save and close.

## 5. Make the recording "raw"
In the GoXLR app, on the Mic page:
- [ ] Turn the **noise gate off**.
- [ ] Turn the **compressor off** (or set its ratio to 1:1).
- [ ] Set every **EQ** band to 0.
- [ ] Leave the mic **gain** where you normally have it.

## 6. Calibrate
```powershell
.\target\release\goxlr-autotune.exe calibrate
```
- [ ] Step 1: stay silent for 5 seconds, keeping your normal room noise (PC fans and so on).
- [ ] Step 2: read the lines on screen at your normal streaming volume until it says **Stop**.
- [ ] A **Measurements** and **Suggested settings** report is printed, with no `error:` line.
- [ ] Sanity check: "Background noise" is lower (more negative) than the "quiet" speech level.
- [ ] Sanity check: "Voice pitch" is roughly right. Typical ranges are 85–180 Hz for deeper voices and
      165–255 Hz for higher voices.
- [ ] The folder `calibration` contains `noise.wav`, `voice.wav` and `suggestion.json`. Play the two WAV
      files: one should be silence and the other you reading.

## 7. Try the suggestion
- [ ] Enter the suggested gate, compressor, EQ and de-esser values in the GoXLR app's Mic page.
- [ ] Record a short clip, or monitor with headphones, and compare with your `before-autotune` profile.
      Write down which sounds better and why (muddy, harsh, cuts off words, pumping, noisy...).
- [ ] Gate check: stay silent. Background noise should be quiet. Then speak softly; your first words
      should **not** be cut off.

## 8. Variations (pick at least two)
- [ ] Turn on a fan or play music quietly in the room and run `calibrate` again. The gate threshold should go **up**.
- [ ] Set `strength = 0.2` in `autotune.toml` and run
      `.\target\release\goxlr-autotune.exe analyse` (it reuses the last recording). The EQ numbers should get **smaller**.
- [ ] Read the script much louder or quieter than normal. Check that the notes mention gain or clipping when appropriate.
- [ ] Pick the wrong device on purpose (`device = "Webcam"`) and run `calibrate`. It should still run;
      the results will just describe that mic instead.

## 9. Dry-run apply (sends nothing)
```powershell
.\target\release\goxlr-autotune.exe apply --serial TEST
```
- [ ] It prints a list of `SetGate...`, `SetCompressor...`, `SetEq...` and `SetDeeser` lines, then
      `Nothing was sent`.
- [ ] Nothing changed in the GoXLR app.

## 10. Put everything back
- [ ] In the GoXLR app, load your `before-autotune` mic profile (or keep the new one if you prefer it).
- [ ] Your mic works in Discord or OBS as before.
- [ ] Optionally delete the `calibration` folder. It contains your voice recording and is never committed.

## Report
In the PR, write:
- Which variations you ran and what changed.
- Whether the suggested settings sounded better, worse or the same, and why.
- Any errors, crashes or confusing messages (copy the text).
