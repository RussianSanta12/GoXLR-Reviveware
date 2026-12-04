//! Turns measurements into suggested GoXLR mic settings.
//!
//! Every value is clamped to the range the GoXLR Utility accepts, so a suggestion can never
//! be rejected by (or do anything unexpected to) the device.

use crate::analysis::{NoiseProfile, TypingProfile, VoiceProfile};
use crate::config::{Config, Model, Tone};
use serde::{Deserialize, Serialize};

pub const FULL_EQ_BANDS: [f32; 10] = [
    31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
/// A band must be this far above the background noise to count as voice (dB).
const NOISE_MARGIN_DB: f32 = 10.0;
/// The band holding the voice's pitch is never cut more than this (dB), to keep its body.
const MAX_BODY_CUT_DB: f32 = 3.0;

pub const MINI_EQ_BANDS: [f32; 6] = [90.0, 250.0, 500.0, 1000.0, 3000.0, 8000.0];

/// Gate attack/release times the GoXLR supports (ms).
pub const GATE_TIMES_MS: [u16; 46] = [
    10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200, 250,
    300, 350, 400, 450, 500, 550, 600, 650, 700, 750, 800, 850, 900, 950, 1000, 1100, 1200, 1300,
    1400, 1500, 1600, 1700, 1800, 1900, 2000,
];
/// Compressor ratios the GoXLR supports.
pub const COMP_RATIOS: [f32; 14] = [
    1.0, 1.1, 1.2, 1.4, 1.6, 1.8, 2.0, 2.5, 3.2, 4.0, 5.6, 8.0, 16.0, 32.0,
];
pub const COMP_ATTACK_MS: [u16; 20] = [
    0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 18, 20, 23, 26, 30, 35, 40,
];
pub const COMP_RELEASE_MS: [u16; 20] = [
    0, 15, 25, 35, 45, 55, 65, 75, 85, 100, 115, 140, 170, 230, 340, 680, 1000, 1500, 2000, 3000,
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Suggestion {
    pub model: Model,
    pub gate: Gate,
    pub compressor: Compressor,
    pub eq: Vec<EqBand>,
    pub deesser_percent: u8,
    /// Plain-language notes and warnings for the user.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gate {
    pub enabled: bool,
    pub threshold_db: i8,
    pub attenuation_percent: u8,
    pub attack_ms: u16,
    pub release_ms: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Compressor {
    pub threshold_db: i8,
    pub ratio: f32,
    pub attack_ms: u16,
    pub release_ms: u16,
    pub makeup_db: i8,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EqBand {
    pub freq_hz: f32,
    pub gain_db: i8,
}

/// Index of the entry in `table` closest to `value`.
pub fn nearest_index<T: Copy + Into<f32>>(table: &[T], value: f32) -> usize {
    table
        .iter()
        .enumerate()
        .min_by(|a, b| {
            ((*a.1).into() - value)
                .abs()
                .total_cmp(&((*b.1).into() - value).abs())
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn clamp_i8(value: f32, lo: i8, hi: i8) -> i8 {
    value.round().clamp(lo as f32, hi as f32) as i8
}

/// Target level (dB relative to 1 kHz) at `hz`, interpolated on a log-frequency scale.
pub fn target_at(curve: &[[f32; 2]], hz: f32) -> f32 {
    let first = curve[0];
    let last = curve[curve.len() - 1];
    if hz <= first[0] {
        return first[1];
    }
    if hz >= last[0] {
        return last[1];
    }
    for w in curve.windows(2) {
        let (a, b) = (w[0], w[1]);
        if hz >= a[0] && hz <= b[0] {
            let t = (hz / a[0]).ln() / (b[0] / a[0]).ln();
            return a[1] + t * (b[1] - a[1]);
        }
    }
    last[1]
}

/// The band in `bands` closest to `freq` on a log-frequency scale. Works for the Mini too,
/// whose bands are not an octave apart and leave gaps (e.g. 127–177 Hz).
fn nearest_band(bands: &[f32], freq: f32) -> f32 {
    bands
        .iter()
        .copied()
        .min_by(|a, b| (a / freq).ln().abs().total_cmp(&(b / freq).ln().abs()))
        .unwrap_or(freq)
}

/// Estimated change in overall voice level (dB) caused by applying `gains` to the voice.
pub fn eq_level_change(voice: &VoiceProfile, eq: &[EqBand]) -> f32 {
    let (mut before, mut after) = (0.0f64, 0.0f64);
    for band in eq {
        if let Some(level) = voice.spectrum.octave_db(band.freq_hz) {
            let power = 10f64.powf(level as f64 / 10.0);
            before += power;
            after += power * 10f64.powf(band.gain_db as f64 / 10.0);
        }
    }
    if before <= 0.0 {
        return 0.0;
    }
    (10.0 * (after / before).log10()) as f32
}

pub fn suggest(
    noise: &NoiseProfile,
    voice: &VoiceProfile,
    typing: Option<&TypingProfile>,
    config: &Config,
) -> Suggestion {
    let mut notes = Vec::new();

    // --- EQ -------------------------------------------------------------------------------
    // Worked out first, because the compressor's makeup gain has to make up for EQ cuts.
    let bands: &[f32] = match config.model {
        Model::Full => &FULL_EQ_BANDS,
        Model::Mini => &MINI_EQ_BANDS,
    };
    let target = config.eq.target();
    let natural = config.eq.tone == Tone::Natural && config.eq.target_curve.is_none();
    let pitch = voice.pitch_hz.unwrap_or(100.0);
    let reference = voice.spectrum.octave_db(1000.0);
    let eq: Vec<EqBand> = bands
        .iter()
        .map(|&hz| {
            let gain = match (voice.spectrum.octave_db(hz), reference) {
                (Some(level), Some(reference)) => {
                    // The whole band sits below the voice's pitch: only rumble lives here.
                    let below_voice = hz * std::f32::consts::SQRT_2 < pitch * 0.9;
                    // The band holding the pitch or its first overtone gives the voice its body.
                    let body =
                        hz == nearest_band(bands, pitch) || hz == nearest_band(bands, pitch * 2.0);
                    // The voice is barely above the background here: boosting adds hiss.
                    let mostly_noise = noise
                        .spectrum
                        .octave_db(hz)
                        .is_some_and(|n| level < n + NOISE_MARGIN_DB);

                    let mut gain = if natural {
                        if below_voice { -6.0 } else { 0.0 }
                    } else {
                        (target_at(&target, hz) - (level - reference)) * config.eq.strength
                    };
                    if below_voice || mostly_noise {
                        gain = gain.min(0.0);
                    }
                    if body {
                        gain = gain.max(-MAX_BODY_CUT_DB);
                    }
                    gain.clamp(-config.eq.max_cut_db, config.eq.max_boost_db)
                }
                _ => 0.0,
            };
            EqBand {
                freq_hz: hz,
                gain_db: clamp_i8(gain, -9, 9),
            }
        })
        .collect();
    let eq_change = eq_level_change(voice, &eq);

    // --- Gate -----------------------------------------------------------------------------
    // Open above the background and (if measured) the keyboard, but stay under quiet speech.
    let keyboard = typing.filter(|t| t.audible(noise));
    let mut lower = noise.p90_db + config.gate.margin_db;
    if let Some(t) = keyboard {
        lower = lower.max(t.click_db + 3.0);
    }
    // Never above quiet speech: a gate that cuts words is worse than one that lets noise through.
    let upper = voice.p10_db - 3.0;
    let threshold = if lower <= upper {
        lower
    } else {
        let loudest_unwanted = keyboard.map_or(noise.p90_db, |t| t.click_db.max(noise.p90_db));
        ((loudest_unwanted + voice.p10_db) / 2.0).min(upper)
    };
    if let Some(t) = keyboard.filter(|t| t.click_db + 3.0 > upper) {
        let gap = voice.p10_db - t.click_db;
        let how_close = if gap <= 0.0 {
            format!(
                "as loud as or louder than your quiet speech ({:+.0} dB)",
                -gap
            )
        } else {
            format!("only {gap:.0} dB below your quiet speech")
        };
        notes.push(format!(
            "Your keyboard clicks reach {:.0} dBFS, {how_close}, so the gate can't fully hide \
             them without cutting soft words. Move the keyboard further from the mic, point the \
             mic away from it, or use a desk mat or quieter switches.",
            t.click_db
        ));
    }
    let gap = voice.p10_db - noise.p90_db;
    if gap < config.gate.min_speech_gap_db {
        notes.push(format!(
            "Background noise is only {gap:.0} dB below your quiet speech. The gate can't remove \
             it without cutting soft words; try reducing noise (fans, PC position) or moving \
             closer to the mic."
        ));
    }
    let mut attenuation = ((noise.p90_db + 75.0) * 3.0).clamp(50.0, 100.0);
    if keyboard.is_some() {
        attenuation = attenuation.max(90.0);
        notes.push(
            "Keyboard noise was detected: the gate is set to hide it while you're silent. \
             Clicks while you are talking will still come through."
                .into(),
        );
    }
    let gate = Gate {
        enabled: true,
        threshold_db: clamp_i8(threshold, -59, 0),
        attenuation_percent: attenuation.round() as u8,
        attack_ms: GATE_TIMES_MS[nearest_index(&GATE_TIMES_MS, 10.0)],
        release_ms: GATE_TIMES_MS[nearest_index(&GATE_TIMES_MS, 200.0)],
    };
    if noise.p90_db < -80.0 {
        notes.push(
            "The background measured as near-silent. If the GoXLR's noise gate was on while \
             recording, turn it off and record again for an accurate result."
                .into(),
        );
    }

    // --- Compressor -----------------------------------------------------------------------
    // Even out the louder half of the speech; more variation gets a firmer ratio.
    let range = voice.p95_db - voice.p10_db;
    let ratio = match range {
        r if r < 10.0 => 2.0,
        r if r < 16.0 => 3.2,
        r if r < 22.0 => 4.0,
        _ => 5.6,
    };
    let comp_threshold = voice.p50_db.clamp(-40.0, 0.0);
    let loud_after = comp_threshold + (voice.p95_db - comp_threshold).max(0.0) / ratio;
    // Bring typical speech to the target, without pushing loud speech past the ceiling,
    // and give back whatever level the EQ cuts took away.
    let makeup = (config.compressor.target_level_db - voice.p50_db)
        .min(config.compressor.peak_ceiling_db - loud_after)
        - eq_change;
    let compressor = Compressor {
        threshold_db: clamp_i8(comp_threshold, -40, 0),
        ratio: COMP_RATIOS[nearest_index(&COMP_RATIOS, ratio)],
        attack_ms: COMP_ATTACK_MS[nearest_index(&COMP_ATTACK_MS, 5.0)],
        release_ms: COMP_RELEASE_MS[nearest_index(&COMP_RELEASE_MS, 100.0)],
        makeup_db: clamp_i8(makeup, -6, 24),
    };
    if voice.p50_db < -30.0 {
        let raise = (-24.0 - voice.p50_db).round();
        notes.push(format!(
            "Your voice reaches the GoXLR quietly ({:.0} dBFS typical). Raise the mic gain by \
             about {raise:.0} dB (Mic page), then run the calibration again. More gain at the \
             mic means less makeup gain is needed, so you stay loud with less background noise.",
            voice.p50_db
        ));
    }
    if makeup > 24.0 {
        notes.push(format!(
            "Reaching the target loudness would need {makeup:.0} dB of makeup gain, but the \
             GoXLR allows 24 dB. You may still sound quiet until the mic gain is raised."
        ));
    }
    if voice.p95_db > -3.0 {
        notes.push("Your loudest speech is close to clipping. Lower the mic gain a little.".into());
    }

    // --- De-esser -------------------------------------------------------------------------
    // Only trust the sibilance measure when both bands clearly contain voice, not background.
    let voice_in_band = |lo: f32, hi: f32| match (
        voice.spectrum.band_db(lo, hi),
        noise.spectrum.band_db(lo, hi),
    ) {
        (Some(v), Some(n)) => v >= n + NOISE_MARGIN_DB,
        (Some(_), None) => true,
        _ => false,
    };
    let sibilance = voice
        .sibilance_db
        .filter(|_| voice_in_band(1000.0, 4000.0) && voice_in_band(5000.0, 9000.0));
    let deesser_percent = match sibilance {
        Some(s) => ((s + 15.0) * 2.5 * config.deesser.sensitivity)
            .clamp(0.0, config.deesser.max_percent as f32)
            .round() as u8,
        None if voice.sibilance_db.is_some() => {
            notes.push(
                "Couldn't separate your \"s\" sounds from the background noise; de-esser left off."
                    .into(),
            );
            0
        }
        None => {
            notes.push(
                "Recording sample rate is too low to judge sibilance; de-esser left off.".into(),
            );
            0
        }
    };

    if let Some(hz) = noise.hum_hz {
        notes.push(format!(
            "A {hz:.0} Hz mains hum was detected. EQ can't fully remove it: check for ground loops, \
             unshielded cables, or a USB hub/power supply near the mic cable."
        ));
    }
    if voice.pitch_hz.is_none() {
        notes.push(
            "Couldn't detect the pitch of your voice; low EQ bands were treated cautiously.".into(),
        );
    }

    Suggestion {
        model: config.model,
        gate,
        compressor,
        eq,
        deesser_percent,
        notes,
    }
}

impl Suggestion {
    /// Human-readable table, in the same terms the official app and the GoXLR Utility use.
    pub fn report(
        &self,
        noise: &NoiseProfile,
        voice: &VoiceProfile,
        typing: Option<&TypingProfile>,
    ) -> String {
        let mut out = String::new();
        out.push_str("Measurements\n");
        out.push_str(&format!(
            "  Background noise : {:.1} dBFS typical, {:.1} dBFS louder moments\n",
            noise.median_db, noise.p90_db
        ));
        out.push_str(&format!(
            "  Speech level     : quiet {:.1} / typical {:.1} / loud {:.1} dBFS ({:.0}% of the recording)\n",
            voice.p10_db,
            voice.p50_db,
            voice.p95_db,
            voice.speech_fraction * 100.0
        ));
        if let Some(p) = voice.pitch_hz {
            out.push_str(&format!("  Voice pitch      : {p:.0} Hz\n"));
        }
        if let Some(s) = voice.sibilance_db {
            out.push_str(&format!(
                "  Sibilance        : {s:.1} dB (5–9 kHz vs 1–4 kHz)\n"
            ));
        }
        if let Some(t) = typing {
            let heard = if t.audible(noise) {
                "audible"
            } else {
                "not audible"
            };
            out.push_str(&format!(
                "  Keyboard         : clicks up to {:.1} dBFS ({heard} over the background)\n",
                t.click_db
            ));
        }
        out.push_str(&format!(
            "  EQ level change  : {:+.1} dB (already made up by the compressor's makeup gain)\n",
            eq_level_change(voice, &self.eq)
        ));

        out.push_str("\nSuggested settings (export them with `export-profile`, or enter them in the Mic page)\n");
        out.push_str(&format!(
            "  Noise gate : ON, threshold {} dB, attenuation {}%, attack {} ms, release {} ms\n",
            self.gate.threshold_db,
            self.gate.attenuation_percent,
            self.gate.attack_ms,
            self.gate.release_ms
        ));
        out.push_str(&format!(
            "  Compressor : threshold {} dB, ratio {}:1, attack {} ms, release {} ms, makeup {} dB\n",
            self.compressor.threshold_db,
            self.compressor.ratio,
            self.compressor.attack_ms,
            self.compressor.release_ms,
            self.compressor.makeup_db
        ));
        out.push_str("  Equaliser  :");
        for band in &self.eq {
            let label = if band.freq_hz >= 1000.0 {
                format!("{}k", band.freq_hz / 1000.0)
            } else {
                format!("{}", band.freq_hz)
            };
            out.push_str(&format!(" {label}={:+}", band.gain_db));
        }
        out.push_str(" (dB)\n");
        out.push_str(&format!("  De-esser   : {}%\n", self.deesser_percent));

        if !self.notes.is_empty() {
            out.push_str("\nNotes\n");
            for note in &self.notes {
                out.push_str(&format!("  - {note}\n"));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{Spectrum, tests::*};
    use crate::analysis::{analyse_noise, analyse_voice};
    use crate::audio::Audio;

    fn profiles(noise_db: f32, voice_db: f32) -> (NoiseProfile, VoiceProfile) {
        let rate = 48_000;
        let bg = noise(rate, 10.0, noise_db, 7);
        let n = analyse_noise(&Audio {
            samples: bg[..rate as usize * 3].to_vec(),
            rate,
        })
        .unwrap();
        let v = analyse_voice(
            &Audio {
                samples: mix(&speechlike(rate, 10.0, 120.0, voice_db), &bg),
                rate,
            },
            &n,
        )
        .unwrap();
        (n, v)
    }

    fn assert_in_range(s: &Suggestion) {
        assert!((-59..=0).contains(&s.gate.threshold_db));
        assert!(s.gate.attenuation_percent <= 100);
        assert!((-40..=0).contains(&s.compressor.threshold_db));
        assert!((-6..=24).contains(&s.compressor.makeup_db));
        assert!(COMP_RATIOS.contains(&s.compressor.ratio));
        assert!(GATE_TIMES_MS.contains(&s.gate.attack_ms));
        assert!(s.eq.iter().all(|b| (-9..=9).contains(&b.gain_db)));
        assert!(s.deesser_percent <= 100);
    }

    #[test]
    fn louder_noise_raises_gate_threshold() {
        let config = Config::default();
        let (n1, v1) = profiles(-70.0, -20.0);
        let (n2, v2) = profiles(-50.0, -20.0);
        let quiet = suggest(&n1, &v1, None, &config);
        let noisy = suggest(&n2, &v2, None, &config);
        assert_in_range(&quiet);
        assert_in_range(&noisy);
        assert!(noisy.gate.threshold_db > quiet.gate.threshold_db);
        assert!(noisy.gate.attenuation_percent >= quiet.gate.attenuation_percent);
        // Gate sits between the noise and quiet speech.
        assert!(quiet.gate.threshold_db as f32 > n1.p90_db);
        assert!((quiet.gate.threshold_db as f32) < v1.p10_db);
    }

    #[test]
    fn mini_gets_six_bands_full_gets_ten() {
        let (n, v) = profiles(-65.0, -20.0);
        let mut config = Config::default();
        assert_eq!(suggest(&n, &v, None, &config).eq.len(), 10);
        config.model = Model::Mini;
        assert_eq!(suggest(&n, &v, None, &config).eq.len(), 6);
    }

    #[test]
    fn extreme_measurements_stay_in_range() {
        let config = Config::default();
        let noise = NoiseProfile {
            median_db: -5.0,
            p90_db: -1.0,
            hum_hz: Some(50.0),
            spectrum: Spectrum::default(),
        };
        let spectrum = Spectrum {
            power: (0..2049)
                .map(|i| if i % 7 == 0 { 1e3 } else { 1e-12 })
                .collect(),
            bin_hz: 48_000.0 / 4096.0,
        };
        let voice = VoiceProfile {
            speech_fraction: 1.0,
            p10_db: -0.5,
            p50_db: 0.0,
            p95_db: 0.0,
            pitch_hz: None,
            sibilance_db: Some(40.0),
            spectrum,
        };
        let s = suggest(&noise, &voice, None, &config);
        assert_in_range(&s);
        assert!(s.notes.iter().any(|n| n.contains("hum")));
    }

    #[test]
    fn no_boost_below_the_voice() {
        let (n, v) = profiles(-65.0, -20.0);
        let s = suggest(&n, &v, None, &Config::default());
        for band in s.eq.iter().filter(|b| b.freq_hz < 90.0) {
            assert!(band.gain_db <= 0, "{band:?}");
        }
    }

    #[test]
    fn target_curve_interpolates() {
        let curve = [[100.0, 0.0], [1000.0, -10.0]];
        assert_eq!(target_at(&curve, 50.0), 0.0);
        assert_eq!(target_at(&curve, 2000.0), -10.0);
        assert!((target_at(&curve, 316.2) + 5.0).abs() < 0.1);
    }
}

#[cfg(test)]
mod noise_band_tests {
    use super::*;
    use crate::analysis::tests::*;
    use crate::analysis::{analyse_noise, analyse_voice};
    use crate::audio::Audio;

    #[test]
    fn bands_with_only_noise_are_never_boosted() {
        // The synthetic voice has nothing above ~1 kHz, so the top bands only hold noise.
        let rate = 48_000;
        let bg = noise(rate, 10.0, -65.0, 9);
        let n = analyse_noise(&Audio {
            samples: bg[..rate as usize * 3].to_vec(),
            rate,
        })
        .unwrap();
        let v = analyse_voice(
            &Audio {
                samples: mix(&speechlike(rate, 10.0, 120.0, -20.0), &bg),
                rate,
            },
            &n,
        )
        .unwrap();
        let s = suggest(&n, &v, None, &Config::default());
        for band in s.eq.iter().filter(|b| b.freq_hz >= 4000.0) {
            assert!(band.gain_db <= 0, "{band:?}");
        }
        // And the de-esser isn't triggered by background hiss.
        assert_eq!(s.deesser_percent, 0);
    }
}

#[cfg(test)]
mod v2_tests {
    use super::*;
    use crate::analysis::tests::*;
    use crate::analysis::{analyse_noise, analyse_typing, analyse_voice};
    use crate::audio::Audio;

    fn setup(pitch: f32) -> (NoiseProfile, VoiceProfile, Vec<f32>) {
        let rate = 48_000;
        let bg = noise(rate, 10.0, -65.0, 21);
        let n = analyse_noise(&Audio {
            samples: bg[..rate as usize * 3].to_vec(),
            rate,
        })
        .unwrap();
        let v = analyse_voice(
            &Audio {
                samples: mix(&speechlike(rate, 10.0, pitch, -25.0), &bg),
                rate,
            },
            &n,
        )
        .unwrap();
        (n, v, bg)
    }

    #[test]
    fn band_with_the_voice_pitch_keeps_its_body() {
        let (n, v, _) = setup(109.0);
        let s = suggest(&n, &v, None, &Config::default());
        let band = |hz: f32| s.eq.iter().find(|b| b.freq_hz == hz).unwrap().gain_db;
        assert!(band(125.0) >= -3, "125 Hz cut {}", band(125.0));
        assert!(band(250.0) >= -3, "250 Hz cut {}", band(250.0));
    }

    #[test]
    fn makeup_gain_gives_back_eq_cuts() {
        let (n, v, _) = setup(120.0);
        let mut config = Config::default();
        config.eq.strength = 0.0;
        let flat = suggest(&n, &v, None, &config);
        config.eq.strength = 1.0;
        let shaped = suggest(&n, &v, None, &config);
        let change = eq_level_change(&v, &shaped.eq);
        assert!(change < 0.0, "expected the EQ to cut overall, got {change}");
        assert!(shaped.compressor.makeup_db > flat.compressor.makeup_db);
    }

    #[test]
    fn keyboard_raises_gate_and_attenuation() {
        let rate = 48_000;
        let (n, v, bg) = setup(120.0);
        let t = analyse_typing(
            &Audio {
                samples: typing(rate, 5.0, -45.0, &bg),
                rate,
            },
            &n,
        )
        .unwrap();
        let without = suggest(&n, &v, None, &Config::default());
        let with = suggest(&n, &v, Some(&t), &Config::default());
        assert!(with.gate.threshold_db > without.gate.threshold_db);
        assert!(with.gate.threshold_db as f32 > t.click_db);
        assert!(with.gate.attenuation_percent >= 90);
        assert!(with.notes.iter().any(|n| n.contains("Keyboard")));
    }

    #[test]
    fn natural_tone_only_cuts_rumble() {
        let (n, v, _) = setup(150.0);
        let mut config = Config::default();
        config.eq.tone = Tone::Natural;
        let s = suggest(&n, &v, None, &config);
        for b in &s.eq {
            if b.freq_hz < 100.0 {
                assert!(b.gain_db < 0, "{b:?}");
            } else {
                assert_eq!(b.gain_db, 0, "{b:?}");
            }
        }
    }

    #[test]
    fn quiet_voice_gets_a_gain_tip() {
        let (n, v, _) = setup(120.0);
        let s = suggest(&n, &v, None, &Config::default());
        assert!(v.p50_db < -30.0);
        assert!(s.notes.iter().any(|n| n.contains("Raise the mic gain")));
    }
}

#[cfg(test)]
mod agent_v2_findings {
    use super::*;
    use crate::analysis::tests::*;
    use crate::analysis::{analyse_noise, analyse_typing, analyse_voice};
    use crate::audio::Audio;

    fn setup(pitch: f32, voice_db: f32) -> (NoiseProfile, VoiceProfile, Vec<f32>) {
        let rate = 48_000;
        let bg = noise(rate, 10.0, -65.0, 31);
        let n = analyse_noise(&Audio {
            samples: bg[..rate as usize * 3].to_vec(),
            rate,
        })
        .unwrap();
        let v = analyse_voice(
            &Audio {
                samples: mix(&speechlike(rate, 10.0, pitch, voice_db), &bg),
                rate,
            },
            &n,
        )
        .unwrap();
        (n, v, bg)
    }

    #[test]
    fn gate_never_above_quiet_speech_even_with_very_loud_keyboard() {
        let rate = 48_000;
        let (n, v, bg) = setup(120.0, -25.0);
        let t = analyse_typing(
            &Audio {
                samples: typing(rate, 5.0, -10.0, &bg),
                rate,
            },
            &n,
        )
        .unwrap();
        assert!(
            t.click_db > v.p10_db,
            "clicks should be louder than quiet speech"
        );
        let s = suggest(&n, &v, Some(&t), &Config::default());
        assert!((s.gate.threshold_db as f32) <= v.p10_db - 3.0 + 0.5);
        let note = s
            .notes
            .iter()
            .find(|n| n.contains("keyboard clicks"))
            .unwrap();
        assert!(note.contains("as loud as or louder"), "{note}");
    }

    #[test]
    fn mini_protects_the_band_nearest_the_voice_pitch() {
        // 130 Hz falls in the gap between the Mini's 90 Hz and 250 Hz bands.
        let (n, v, _) = setup(130.0, -25.0);
        let config = Config {
            model: Model::Mini,
            ..Config::default()
        };
        let s = suggest(&n, &v, None, &config);
        let band = |hz: f32| s.eq.iter().find(|b| b.freq_hz == hz).unwrap().gain_db;
        assert!(band(90.0) >= -3, "90 Hz cut {}", band(90.0));
        assert!(band(250.0) >= -3, "250 Hz cut {}", band(250.0));
    }

    #[test]
    fn close_background_noise_uses_min_speech_gap() {
        let (n, v, _) = setup(120.0, -25.0);
        let config = Config {
            gate: crate::config::GateConfig {
                margin_db: 6.0,
                min_speech_gap_db: 30.0,
            },
            ..Config::default()
        };
        let s = suggest(&n, &v, None, &config);
        assert!(
            s.notes
                .iter()
                .any(|n| n.contains("Background noise is only"))
        );
    }
}
