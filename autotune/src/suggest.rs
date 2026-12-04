//! Turns measurements into suggested GoXLR mic settings.
//!
//! Every value is clamped to the range the GoXLR Utility accepts, so a suggestion can never
//! be rejected by (or do anything unexpected to) the device.

use crate::analysis::{NoiseProfile, VoiceProfile};
use crate::config::{Config, Model};
use serde::{Deserialize, Serialize};

pub const FULL_EQ_BANDS: [f32; 10] = [
    31.0, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
/// A band must be this far above the background noise to count as voice (dB).
const NOISE_MARGIN_DB: f32 = 10.0;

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

pub fn suggest(noise: &NoiseProfile, voice: &VoiceProfile, config: &Config) -> Suggestion {
    let mut notes = Vec::new();

    // --- Gate -----------------------------------------------------------------------------
    // Open just above the louder background moments, but stay under quiet speech.
    let gap = voice.p10_db - noise.p90_db;
    let mut threshold = noise.p90_db + config.gate.margin_db;
    if gap < config.gate.min_speech_gap_db {
        threshold = noise.p90_db + gap / 2.0;
        notes.push(format!(
            "Background noise is only {gap:.0} dB below your quiet speech. The gate may cut off \
             soft words; try reducing noise (fans, PC position) or moving closer to the mic."
        ));
    } else {
        threshold = threshold.min(voice.p10_db - 3.0);
    }
    let attenuation = ((noise.p90_db + 75.0) * 3.0).clamp(30.0, 100.0);
    let gate = Gate {
        enabled: true,
        threshold_db: clamp_i8(threshold, -59, 0),
        attenuation_percent: attenuation.round() as u8,
        attack_ms: GATE_TIMES_MS[nearest_index(&GATE_TIMES_MS, 10.0)],
        release_ms: GATE_TIMES_MS[nearest_index(&GATE_TIMES_MS, 200.0)],
    };
    if noise.p90_db < -80.0 {
        notes.push(
            "The background measured as near-silent. If the official app's noise gate was on while \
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
    let makeup = (config.compressor.target_level_db - voice.p50_db)
        .min(config.compressor.peak_ceiling_db - loud_after);
    let compressor = Compressor {
        threshold_db: clamp_i8(comp_threshold, -40, 0),
        ratio: COMP_RATIOS[nearest_index(&COMP_RATIOS, ratio)],
        attack_ms: COMP_ATTACK_MS[nearest_index(&COMP_ATTACK_MS, 5.0)],
        release_ms: COMP_RELEASE_MS[nearest_index(&COMP_RELEASE_MS, 100.0)],
        makeup_db: clamp_i8(makeup, -6, 24),
    };
    if voice.p50_db < -40.0 {
        notes.push(format!(
            "Your voice is quiet ({:.0} dBFS typical). Raise the mic gain on the GoXLR rather \
             than relying on makeup gain, then run the calibration again.",
            voice.p50_db
        ));
    }
    if voice.p95_db > -3.0 {
        notes.push("Your loudest speech is close to clipping. Lower the mic gain a little.".into());
    }

    // --- EQ -------------------------------------------------------------------------------
    let bands: &[f32] = match config.model {
        Model::Full => &FULL_EQ_BANDS,
        Model::Mini => &MINI_EQ_BANDS,
    };
    let reference = voice.spectrum.octave_db(1000.0);
    let eq = bands
        .iter()
        .map(|&hz| {
            let gain = match (voice.spectrum.octave_db(hz), reference) {
                (Some(level), Some(reference)) => {
                    let measured = level - reference;
                    let mut gain =
                        (target_at(&config.eq.target_curve, hz) - measured) * config.eq.strength;
                    // Never boost below the voice: that only adds rumble and noise.
                    let below_voice = voice.pitch_hz.map(|p| hz < p * 0.8).unwrap_or(hz < 80.0);
                    // Never boost a band where the voice is barely above the background:
                    // that would mostly turn up hiss.
                    let mostly_noise = noise
                        .spectrum
                        .octave_db(hz)
                        .is_some_and(|n| level < n + NOISE_MARGIN_DB);
                    if below_voice || mostly_noise {
                        gain = gain.min(0.0);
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
        Some(s) => ((s + 25.0) * 3.0 * config.deesser.sensitivity)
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
    pub fn report(&self, noise: &NoiseProfile, voice: &VoiceProfile) -> String {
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

        out.push_str("\nSuggested settings (enter these in the Mic section of your GoXLR app)\n");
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
        let quiet = suggest(&n1, &v1, &config);
        let noisy = suggest(&n2, &v2, &config);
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
        assert_eq!(suggest(&n, &v, &config).eq.len(), 10);
        config.model = Model::Mini;
        assert_eq!(suggest(&n, &v, &config).eq.len(), 6);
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
        let s = suggest(&noise, &voice, &config);
        assert_in_range(&s);
        assert!(s.notes.iter().any(|n| n.contains("hum")));
    }

    #[test]
    fn no_boost_below_the_voice() {
        let (n, v) = profiles(-65.0, -20.0);
        let s = suggest(&n, &v, &Config::default());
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
        let s = suggest(&n, &v, &Config::default());
        for band in s.eq.iter().filter(|b| b.freq_hz >= 4000.0) {
            assert!(band.gain_db <= 0, "{band:?}");
        }
        // And the de-esser isn't triggered by background hiss.
        assert_eq!(s.deesser_percent, 0);
    }
}
