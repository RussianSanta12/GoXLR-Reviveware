//! User configuration, loaded from `autotune.toml`.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The commented file written by `init-config`. Every value is the default.
pub const DEFAULT_CONFIG_FILE: &str = r#"# GoXLR Autotune settings. Delete any line to go back to its default.

# Part of the recording device name, from `goxlr-autotune devices`.
# Remove the # below to record the GoXLR's Chat Mic channel; while it stays commented,
# the Windows default recording device is used.
# device = "Chat Mic"

noise_seconds = 5.0      # 1-60: silence recorded to measure background noise
voice_seconds = 20.0     # 5-120: reading-aloud recorded to measure your voice
model = "full"           # "full" (10-band EQ) or "mini" (6-band EQ)
daemon_url = "http://localhost:14564"   # GoXLR Utility address, used by `apply` only

[gate]
margin_db = 6.0          # how far above background noise the gate opens
min_speech_gap_db = 6.0  # warn when quiet speech is closer than this to the noise

[compressor]
target_level_db = -18.0  # typical speaking level to aim for (dBFS)
peak_ceiling_db = -3.0   # keep loud speech below this (dBFS)

[eq]
strength = 0.5           # 0 = no EQ changes, 1 = fully match the target curve
max_boost_db = 6.0       # 0-9
max_cut_db = 9.0         # 0-9
# Target tone as [frequency Hz, dB relative to 1 kHz]. Raise the 2k/4k points for a
# brighter voice, or the 125/250 points for a warmer one.
target_curve = [
  [31.0, -30.0], [63.0, -20.0], [125.0, -8.0], [250.0, -2.0], [500.0, 0.0],
  [1000.0, 0.0], [2000.0, -4.0], [4000.0, -8.0], [8000.0, -13.0], [16000.0, -24.0],
]

[deesser]
sensitivity = 1.0        # 0 turns the de-esser suggestion off; 1.5 is more aggressive
max_percent = 70         # upper limit (percent)
"#;

/// Which GoXLR model the suggestions are for. The Mini has a 6-band EQ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    Full,
    Mini,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Part of the Windows input device name to record from, e.g. "Chat Mic".
    /// Leave unset to use the system default recording device.
    pub device: Option<String>,
    /// Seconds of silence to record for the background-noise measurement.
    pub noise_seconds: f32,
    /// Seconds of reading aloud to record for the voice measurement.
    pub voice_seconds: f32,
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
    /// How much of the measured difference to correct, 0.0–1.0.
    /// 0.5 means "go half way to the target" and keeps the voice natural.
    pub strength: f32,
    /// Largest boost allowed on any band (dB, max 9).
    pub max_boost_db: f32,
    /// Largest cut allowed on any band (dB, max 9).
    pub max_cut_db: f32,
    /// Target tone as `[frequency_hz, level_db]` points, relative to 1 kHz,
    /// measured as octave-band energy (pink noise reads flat).
    pub target_curve: Vec<[f32; 2]>,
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
            voice_seconds: 20.0,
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
            target_level_db: -18.0,
            peak_ceiling_db: -3.0,
        }
    }
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            strength: 0.5,
            max_boost_db: 6.0,
            max_cut_db: 9.0,
            target_curve: vec![
                [31.0, -30.0],
                [63.0, -20.0],
                [125.0, -8.0],
                [250.0, -2.0],
                [500.0, 0.0],
                [1000.0, 0.0],
                [2000.0, -4.0],
                [4000.0, -8.0],
                [8000.0, -13.0],
                [16000.0, -24.0],
            ],
        }
    }
}

impl Default for DeesserConfig {
    fn default() -> Self {
        Self {
            sensitivity: 1.0,
            max_percent: 70,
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
        anyhow::ensure!(
            (1.0..=60.0).contains(&self.noise_seconds),
            "noise_seconds must be between 1 and 60"
        );
        anyhow::ensure!(
            (5.0..=120.0).contains(&self.voice_seconds),
            "voice_seconds must be between 5 and 120"
        );
        anyhow::ensure!(
            (0.0..=1.0).contains(&self.eq.strength),
            "eq.strength must be between 0.0 and 1.0"
        );
        anyhow::ensure!(
            (0.0..=9.0).contains(&self.eq.max_boost_db)
                && (0.0..=9.0).contains(&self.eq.max_cut_db),
            "eq.max_boost_db and eq.max_cut_db must be between 0 and 9"
        );
        anyhow::ensure!(
            self.eq.target_curve.len() >= 2,
            "eq.target_curve needs at least two points"
        );
        anyhow::ensure!(
            self.eq
                .target_curve
                .windows(2)
                .all(|w| w[0][0] > 0.0 && w[0][0] < w[1][0]),
            "eq.target_curve frequencies must be positive and in increasing order"
        );
        anyhow::ensure!(
            self.deesser.sensitivity >= 0.0 && self.deesser.max_percent <= 100,
            "deesser.sensitivity must be >= 0 and deesser.max_percent <= 100"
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
        assert_eq!(parsed.voice_seconds, 20.0);
    }

    #[test]
    fn rejects_unknown_keys_and_bad_values() {
        assert!(toml::from_str::<Config>("modle = \"mini\"").is_err());
        let mut config = Config::default();
        config.eq.strength = 2.0;
        assert!(config.validate().is_err());
    }
}
