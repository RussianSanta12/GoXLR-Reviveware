//! Writing a suggestion into a GoXLR mic profile file (`.goxlrMicProfile`).
//!
//! Safety:
//! - The new profile is always a **new file**; an existing profile is never overwritten.
//! - The base profile is only read. Everything not covered by the suggestion (mic type, gain,
//!   bleep level, fine-tune settings...) is copied from it unchanged.
//! - Nothing is sent to the device. The user loads the new profile in their GoXLR app.

use crate::config::Model;
use crate::suggest::{
    COMP_ATTACK_MS, COMP_RATIOS, COMP_RELEASE_MS, GATE_TIMES_MS, Suggestion, nearest_index,
};
use anyhow::{Context, Result, bail};
use goxlr_profile_loader::mic_profile::MicProfileSettings;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "goxlrMicProfile";

/// The folder the official GoXLR app keeps mic profiles in, if it can be found.
/// Checks `Documents\GoXLR\MicProfiles`, including a OneDrive-redirected Documents folder.
pub fn default_mic_profile_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(onedrive) = std::env::var("OneDrive") {
        candidates.push(PathBuf::from(onedrive).join("Documents"));
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        candidates.push(PathBuf::from(&home).join("OneDrive").join("Documents"));
        candidates.push(PathBuf::from(&home).join("Documents"));
    }
    candidates
        .into_iter()
        .map(|docs| docs.join("GoXLR").join("MicProfiles"))
        .find(|dir| dir.is_dir())
}

/// Mic profiles in `dir`, by name (without the extension), sorted.
pub fn list_profiles(dir: &Path) -> Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .with_context(|| format!("could not read {}", dir.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    Ok(names)
}

/// Turn a profile name or path into a path. A bare name is looked up in `dir`.
pub fn resolve(name_or_path: &str, dir: Option<&Path>) -> Result<PathBuf> {
    // A bare name is looked up in the profile folder first, so a stray file with the same
    // name in the current folder can't be picked by accident.
    if let Some(dir) = dir {
        let in_dir = dir.join(format!("{name_or_path}.{EXTENSION}"));
        if in_dir.is_file() {
            return Ok(in_dir);
        }
    }
    let as_path = PathBuf::from(name_or_path);
    if as_path.is_file() {
        return Ok(as_path);
    }
    bail!(
        "mic profile \"{name_or_path}\" not found (run `goxlr-autotune list-profiles` to see them)"
    )
}

/// Load `base`, apply `s` to it, and return the new profile.
pub fn build(base: &Path, s: &Suggestion) -> Result<MicProfileSettings> {
    let file = File::open(base).with_context(|| format!("could not open {}", base.display()))?;
    let mut profile = MicProfileSettings::load(BufReader::new(file))
        .with_context(|| format!("{} is not a valid GoXLR mic profile", base.display()))?;

    let gate = profile.gate_mut();
    gate.set_enabled(s.gate.enabled)?;
    gate.set_threshold(s.gate.threshold_db.clamp(-59, 0))?;
    gate.set_attenuation(s.gate.attenuation_percent.min(100))?;
    gate.set_attack(nearest_index(&GATE_TIMES_MS, s.gate.attack_ms as f32) as u8)?;
    gate.set_release(nearest_index(&GATE_TIMES_MS, s.gate.release_ms as f32) as u8)?;

    let comp = profile.compressor_mut();
    comp.set_threshold(s.compressor.threshold_db.clamp(-40, 0))?;
    comp.set_ratio(nearest_index(&COMP_RATIOS, s.compressor.ratio) as u8)?;
    comp.set_attack(nearest_index(&COMP_ATTACK_MS, s.compressor.attack_ms as f32) as u8)?;
    comp.set_release(nearest_index(&COMP_RELEASE_MS, s.compressor.release_ms as f32) as u8)?;
    comp.set_makeup_gain(s.compressor.makeup_db.clamp(-6, 24))?;

    for band in &s.eq {
        let gain = band.gain_db.clamp(-9, 9);
        match s.model {
            Model::Full => {
                let eq = profile.equalizer_mut();
                match band.freq_hz as u32 {
                    31 => eq.set_eq_31h_gain(gain)?,
                    63 => eq.set_eq_63h_gain(gain)?,
                    125 => eq.set_eq_125h_gain(gain)?,
                    250 => eq.set_eq_250h_gain(gain)?,
                    500 => eq.set_eq_500h_gain(gain)?,
                    1000 => eq.set_eq_1k_gain(gain)?,
                    2000 => eq.set_eq_2k_gain(gain)?,
                    4000 => eq.set_eq_4k_gain(gain)?,
                    8000 => eq.set_eq_8k_gain(gain)?,
                    16000 => eq.set_eq_16k_gain(gain)?,
                    other => bail!("{other} Hz is not an EQ band on the full GoXLR"),
                }
            }
            Model::Mini => {
                let eq = profile.equalizer_mini_mut();
                match band.freq_hz as u32 {
                    90 => eq.set_eq_90h_gain(gain)?,
                    250 => eq.set_eq_250h_gain(gain)?,
                    500 => eq.set_eq_500h_gain(gain)?,
                    1000 => eq.set_eq_1k_gain(gain)?,
                    3000 => eq.set_eq_3k_gain(gain)?,
                    8000 => eq.set_eq_8k_gain(gain)?,
                    other => bail!("{other} Hz is not an EQ band on the GoXLR Mini"),
                }
            }
        }
    }
    profile.set_deess(s.deesser_percent.min(100))?;

    // Show the detailed (advanced) EQ, compressor and gate pages, where these values live.
    let ui = profile.ui_setup_mut();
    ui.set_eq_advanced(true);
    ui.set_comp_advanced(true);
    ui.set_gate_advanced(true);
    Ok(profile)
}

/// Write the suggestion as a new mic profile named `name` in `dir`. Never overwrites.
/// Returns the path written.
pub fn export(base: &Path, s: &Suggestion, dir: &Path, name: &str) -> Result<PathBuf> {
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "LPT1", "LPT2", "LPT3",
    ];
    if name.trim() != name
        || name.is_empty()
        || name.starts_with('.')
        || name.ends_with('.')
        || name.chars().any(|c| c.is_control())
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        || reserved.contains(&name.to_uppercase().as_str())
    {
        bail!(
            "\"{name}\" can't be used as a profile name (use letters, numbers, spaces and \
             dashes; no / \\ : * ? \" < > |, and no leading or trailing dots or spaces)"
        );
    }
    let out = dir.join(format!("{name}.{EXTENSION}"));
    if out.exists() {
        bail!(
            "a mic profile called \"{name}\" already exists in {}; choose another --name",
            dir.display()
        );
    }
    let profile = build(base, s)?;

    let mut bytes = Vec::new();
    profile.write_to(&mut bytes)?;
    // Make sure what we wrote can be read back before putting it where the app will see it.
    MicProfileSettings::load(bytes.as_slice())
        .context("the new profile could not be read back; nothing was written")?;

    let mut file =
        File::create_new(&out).with_context(|| format!("could not create {}", out.display()))?;
    if let Err(err) = std::io::Write::write_all(&mut file, &bytes).and_then(|_| file.sync_all()) {
        // Don't leave a half-written profile where the GoXLR app would see it.
        drop(file);
        let _ = std::fs::remove_file(&out);
        return Err(err).with_context(|| format!("could not write {}", out.display()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::suggest::{Compressor, EqBand, FULL_EQ_BANDS, Gate, MINI_EQ_BANDS};

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/upstream-DEFAULT.goxlrMicProfile")
    }

    fn sample(model: Model) -> Suggestion {
        let bands: &[f32] = if model == Model::Full {
            &FULL_EQ_BANDS
        } else {
            &MINI_EQ_BANDS
        };
        Suggestion {
            model,
            gate: Gate {
                enabled: true,
                threshold_db: -42,
                attenuation_percent: 90,
                attack_ms: 10,
                release_ms: 200,
            },
            compressor: Compressor {
                threshold_db: -28,
                ratio: 4.0,
                attack_ms: 5,
                release_ms: 100,
                makeup_db: 18,
            },
            eq: bands
                .iter()
                .enumerate()
                .map(|(i, &f)| EqBand {
                    freq_hz: f,
                    gain_db: i as i8 - 3,
                })
                .collect(),
            deesser_percent: 15,
            notes: vec![],
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("autotune-prof-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn export_writes_values_and_reads_back() {
        let dir = temp_dir("ok");
        let out = export(&fixture(), &sample(Model::Full), &dir, "Autotune test").unwrap();
        let p = MicProfileSettings::load(BufReader::new(File::open(&out).unwrap())).unwrap();
        assert_eq!(p.gate().threshold(), -42);
        assert_eq!(p.gate().attenuation(), 90);
        assert_eq!(p.compressor().threshold(), -28);
        assert_eq!(p.compressor().makeup(), 18);
        assert_eq!(p.compressor().ratio(), 9); // 4.0:1
        assert_eq!(p.equalizer().eq_31h_gain(), -3);
        assert_eq!(p.equalizer().eq_16k_gain(), 6);
        assert_eq!(p.deess(), 15);
        assert!(p.ui_setup().eq_advanced());
        assert_eq!(
            list_profiles(&dir).unwrap(),
            vec!["Autotune test".to_string()]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn export_never_overwrites() {
        let dir = temp_dir("dup");
        export(&fixture(), &sample(Model::Full), &dir, "Same").unwrap();
        let before = std::fs::read(dir.join("Same.goxlrMicProfile")).unwrap();
        let mut other = sample(Model::Full);
        other.gate.threshold_db = -20;
        assert!(export(&fixture(), &other, &dir, "Same").is_err());
        assert_eq!(
            std::fs::read(dir.join("Same.goxlrMicProfile")).unwrap(),
            before
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn mini_profile_and_bad_names() {
        let dir = temp_dir("mini");
        let out = export(&fixture(), &sample(Model::Mini), &dir, "Mini").unwrap();
        let p = MicProfileSettings::load(BufReader::new(File::open(&out).unwrap())).unwrap();
        assert_eq!(p.equalizer_mini().eq_90h_gain(), -3);
        assert!(export(&fixture(), &sample(Model::Full), &dir, "a/b").is_err());
        assert!(export(&fixture(), &sample(Model::Full), &dir, " ").is_err());
        assert!(resolve("does-not-exist", Some(&dir)).is_err());
        assert_eq!(resolve("Mini", Some(&dir)).unwrap(), out);
        std::fs::remove_dir_all(&dir).ok();
    }
}
