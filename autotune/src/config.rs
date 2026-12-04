//! User configuration, loaded from `autotune.toml`.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The commented file written by `init-config`. Every value is the default.
pub const DEFAULT_CONFIG_FILE: &str = r#"# GoXLR Autotune settings. Delete any line to go back to its default.

# Part of the recording device name, from `goxlr-autotune devices`.
# While this stays commented, the GoXLR's "Chat Mic" is used if one is found,
# otherwise the Windows default recording device.
# device = "Chat Mic"

noise_seconds = 5.0       # 1-60: silence recorded to measure background noise
voice_min_seconds = 15.0  # 5-300: reading can't be finished (Enter) before this
voice_max_seconds = 90.0  # 10-300: reading stops automatically after this
typing_seconds = 8.0      # 0 to skip, or 3-60: typing recorded to measure keyboard noise
model = "full"            # "full" (10-band EQ) or "mini" (6-band EQ)
daemon_url = "http://localhost:14564"   # GoXLR Utility address, used by `apply` only

[gate]
margin_db = 6.0           # how far above background noise the gate opens
min_speech_gap_db = 6.0   # warn when quiet speech is closer than this to the noise

[compressor]
target_level_db = -14.0   # typical speaking level to aim for (dBFS)
peak_ceiling_db = -3.0    # keep loud speech below this (dBFS)

[eq]
# Overall tone to aim for:
#   "balanced" clear and full (default)
#   "warm"     more body, softer top
#   "bright"   more presence and air
#   "natural"  only removes rumble below your voice, keeps your tone as it is
tone = "balanced"
strength = 0.5            # 0 = no EQ changes, 1 = fully match the tone
max_boost_db = 6.0        # 0-9
max_cut_db = 9.0          # 0-9
# Advanced: your own target instead of `tone`, as [frequency Hz, dB relative to 1 kHz].
# target_curve = [[31.0, -30.0], [125.0, -5.0], [1000.0, 0.0], [8000.0, -8.0], [16000.0, -16.0]]

[deesser]
sensitivity = 1.0         # 0 turns the de-esser suggestion off; 1.5 is more aggressive
max_percent = 60          # upper limit (percent)
"#;

/// Which GoXLR model the suggestions are for. The Mini has a 6-band EQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    Full,
    Mini,
}

/// Target tone presets. Curves are octave-band levels relative to 1 kHz (pink noise reads flat).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Balanced,
    Warm,
    Bright,
    Natural,
}

impl Tone {
    pub fn curve(self) -> Vec<[f32; 2]> {
        let points: &[(f32, f32)] = match self {
            Tone::Balanced => &[
                (31.0, -30.0),
                (63.0, -18.0),
                (125.0, -5.0),
                (250.0, -1.0),
                (500.0, 0.0),
                (1000.0, 0.0),
                (2000.0, -2.0),
                (4000.0, -4.0),
                (8000.0, -8.0),
                (16000.0, -16.0),
            ],
            Tone::Warm => &[
                (31.0, -28.0),
                (63.0, -15.0),
                (125.0, -2.0),
                (250.0, 1.0),
                (500.0, 0.0),
                (1000.0, 0.0),
                (2000.0, -3.0),
                (4000.0, -6.0),
                (8000.0, -11.0),
                (16000.0, -20.0),
            ],
            Tone::Bright => &[
                (31.0, -30.0),
                (63.0, -20.0),
                (125.0, -6.0),
                (250.0, -2.0),
                (500.0, 0.0),
                (1000.0, 0.0),
                (2000.0, -1.0),
                (4000.0, -2.0),
                (8000.0, -5.0),
                (16000.0, -12.0),
            ],
            // "Natural" keeps the measured tone; the curve is unused (see suggest.rs).
            Tone::Natural => &[(31.0, 0.0), (16000.0, 0.0)],
        };
        points.iter().map(|&(f, d)| [f, d]).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Part of the Windows input device name to record from, e.g. "Chat Mic".
    /// When unset, a "Chat Mic" device is used if found, otherwise the system default.
    pub device: Option<String>,
    /// Seconds of silence to record for the background-noise measurement.
    pub noise_seconds: f32,
    /// Reading can't be ended with Enter before this many seconds.
    pub voice_min_seconds: f32,
    /// Reading stops automatically after this many seconds.
    #[serde(alias = "voice_seconds")]
    pub voice_max_seconds: f32,
    /// Seconds of typing to record for the keyboard-noise measurement (0 skips it).
    pub typing_seconds: f32,
    /// GoXLR model: "full" or "mini".
    pub model: Model,
    /// Address of the GoXLR Utility daemon (only used by `apply`).
    pub daemon_url: String,
    pub gate: GateConfig,
    pub compressor: CompressorConfig,
    pub eq: EqConfig,
    pub deesser: DeesserConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GateConfig {
    /// How far above the background noise the gate opens (dB).
    pub margin_db: f32,
    /// Warn if quiet speech is closer than this to the noise (dB).
    pub min_speech_gap_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CompressorConfig {
    /// Desired typical speaking level after the compressor (dBFS).
    pub target_level_db: f32,
    /// Never let loud speech go above this after makeup gain (dBFS).
    pub peak_ceiling_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EqConfig {
    /// Tone preset to aim for.
    pub tone: Tone,
    /// How much of the measured difference to correct, 0.0–1.0.
    pub strength: f32,
    /// Largest boost allowed on any band (dB, max 9).
    pub max_boost_db: f32,
    /// Largest cut allowed on any band (dB, max 9).
    pub max_cut_db: f32,
    /// Custom target as `[frequency_hz, level_db]` points relative to 1 kHz. Overrides `tone`.
    pub target_curve: Option<Vec<[f32; 2]>>,
}

impl EqConfig {
    /// The curve the EQ aims for: the custom curve if given, otherwise the tone preset.
    pub fn target(&self) -> Vec<[f32; 2]> {
        self.target_curve
            .clone()
            .unwrap_or_else(|| self.tone.curve())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeesserConfig {
    /// Multiplier for the de-esser suggestion. 0 disables it, 1 is normal.
    pub sensitivity: f32,
    /// Upper limit for the de-esser (percent).
    pub max_percent: u8,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            device: None,
            noise_seconds: 5.0,
            voice_min_seconds: 15.0,
            voice_max_seconds: 90.0,
            typing_seconds: 8.0,
            model: Model::Full,
            daemon_url: "http://localhost:14564".into(),
            gate: GateConfig::default(),
            compressor: CompressorConfig::default(),
            eq: EqConfig::default(),
            deesser: DeesserConfig::default(),
        }
    }
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            margin_db: 6.0,
            min_speech_gap_db: 6.0,
        }
    }
}

impl Default for CompressorConfig {
    fn default() -> Self {
        Self {
            target_level_db: -14.0,
            peak_ceiling_db: -3.0,
        }
    }
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            tone: Tone::Balanced,
            strength: 0.5,
            max_boost_db: 6.0,
            max_cut_db: 9.0,
            target_curve: None,
        }
    }
}

impl Default for DeesserConfig {
    fn default() -> Self {
        Self {
            sensitivity: 1.0,
            max_percent: 60,
        }
    }
}

impl Config {
    /// Load a config file. A missing file gives the defaults.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("could not read config file {}", path.display()))?;
        let config: Config = toml::from_str(&text)
            .with_context(|| format!("config file {} is not valid", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn validate(&self) -> Result<()> {
        let between = |v: f32, lo: f32, hi: f32| v.is_finite() && (lo..=hi).contains(&v);
        anyhow::ensure!(
            between(self.noise_seconds, 1.0, 60.0),
            "noise_seconds must be between 1 and 60"
        );
        anyhow::ensure!(
            between(self.voice_max_seconds, 10.0, 300.0),
            "voice_max_seconds must be between 10 and 300"
        );
        anyhow::ensure!(
            between(self.voice_min_seconds, 5.0, self.voice_max_seconds),
            "voice_min_seconds must be between 5 and voice_max_seconds"
        );
        anyhow::ensure!(
            self.typing_seconds == 0.0 || between(self.typing_seconds, 3.0, 60.0),
            "typing_seconds must be 0 (skip) or between 3 and 60"
        );
        anyhow::ensure!(
            between(self.gate.margin_db, 0.0, 30.0)
                && between(self.gate.min_speech_gap_db, 0.0, 30.0),
            "gate.margin_db and gate.min_speech_gap_db must be between 0 and 30"
        );
        anyhow::ensure!(
            between(self.compressor.target_level_db, -40.0, 0.0)
                && between(self.compressor.peak_ceiling_db, -20.0, 0.0),
            "compressor.target_level_db must be -40..0 and compressor.peak_ceiling_db -20..0"
        );
        anyhow::ensure!(
            between(self.eq.strength, 0.0, 1.0),
            "eq.strength must be between 0.0 and 1.0"
        );
        anyhow::ensure!(
            between(self.eq.max_boost_db, 0.0, 9.0) && between(self.eq.max_cut_db, 0.0, 9.0),
            "eq.max_boost_db and eq.max_cut_db must be between 0 and 9"
        );
        if let Some(curve) = &self.eq.target_curve {
            anyhow::ensure!(
                curve.len() >= 2,
                "eq.target_curve needs at least two points"
            );
            anyhow::ensure!(
                curve.iter().all(|p| p[0] > 0.0 && p[1].is_finite())
                    && curve.windows(2).all(|w| w[0][0] < w[1][0]),
                "eq.target_curve frequencies must be positive and in increasing order"
            );
        }
        anyhow::ensure!(
            between(self.deesser.sensitivity, 0.0, 5.0) && self.deesser.max_percent <= 100,
            "deesser.sensitivity must be 0..5 and deesser.max_percent <= 100"
        );
        Ok(())
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).expect("config always serialises")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_round_trip() {
        let config = Config::default();
        config.validate().unwrap();
        let parsed: Config = toml::from_str(&config.to_toml()).unwrap();
        parsed.validate().unwrap();
        assert_eq!(parsed.model, Model::Full);
    }

    #[test]
    fn template_file_matches_defaults() {
        let parsed: Config = toml::from_str(DEFAULT_CONFIG_FILE).unwrap();
        parsed.validate().unwrap();
        assert_eq!(parsed.to_toml(), Config::default().to_toml());
    }

    #[test]
    fn partial_file_uses_defaults() {
        let parsed: Config = toml::from_str("model = \"mini\"\n[eq]\nstrength = 0.3\n").unwrap();
        assert_eq!(parsed.model, Model::Mini);
        assert_eq!(parsed.eq.strength, 0.3);
        assert_eq!(parsed.voice_max_seconds, 90.0);
    }

    #[test]
    fn old_voice_seconds_key_still_loads() {
        let parsed: Config = toml::from_str("voice_seconds = 40.0").unwrap();
        assert_eq!(parsed.voice_max_seconds, 40.0);
    }

    #[test]
    fn custom_curve_overrides_tone() {
        let mut eq = EqConfig::default();
        assert_eq!(eq.target(), Tone::Balanced.curve());
        eq.target_curve = Some(vec![[100.0, 1.0], [1000.0, 0.0]]);
        assert_eq!(eq.target(), vec![[100.0, 1.0], [1000.0, 0.0]]);
    }

    #[test]
    fn rejects_unknown_keys_and_bad_values() {
        assert!(toml::from_str::<Config>("modle = \"mini\"").is_err());
        assert!(toml::from_str::<Config>("[eq]\ntone = \"loud\"").is_err());
        let mut config = Config::default();
        config.eq.strength = 2.0;
        assert!(config.validate().is_err());
        let mut config = Config::default();
        config.deesser.sensitivity = f32::INFINITY;
        assert!(config.validate().is_err());
        let config = Config {
            typing_seconds: 1.0,
            ..Config::default()
        };
        assert!(config.validate().is_err());
    }
}
