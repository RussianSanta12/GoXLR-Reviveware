//! Before/after comparison of two recordings made through the GoXLR with different profiles.
//!
//! Both folders are made with `record` (noise.wav, voice.wav and optionally typing.wav) while a
//! profile is active. Because the GoXLR's Chat Mic is *after* its processing, these recordings
//! show what listeners actually hear with each profile.

use crate::analysis::{
    NoiseProfile, TypingProfile, VoiceProfile, analyse_noise, analyse_typing, analyse_voice,
};
use crate::audio::load_wav;
use crate::config::Config;
use crate::suggest::{FULL_EQ_BANDS, target_at};
use anyhow::{Context, Result};
use std::path::Path;

/// What one recording session sounds like.
#[derive(Debug, Clone)]
pub struct Summary {
    /// Typical speech level (dBFS).
    pub speech_db: f32,
    /// Loud speech level (dBFS).
    pub loud_db: f32,
    /// Background level while silent (dBFS).
    pub background_db: f32,
    /// Keyboard click level while silent and typing (dBFS), if typing was recorded.
    pub keyboard_db: Option<f32>,
    /// How far the voice's tone is from the target tone (average dB difference across bands).
    pub tone_distance_db: Option<f32>,
    /// Low (63–250 Hz) minus high (2–8 kHz) energy, in dB. Higher means darker/fuller.
    pub low_high_balance_db: Option<f32>,
    /// "s" energy relative to 1–4 kHz (dB).
    pub sibilance_db: Option<f32>,
}

pub fn summarise(dir: &Path, config: &Config) -> Result<Summary> {
    let noise_audio = load_wav(&dir.join("noise.wav")).with_context(|| {
        format!(
            "could not load noise.wav in {} (made by `record`)",
            dir.display()
        )
    })?;
    let voice_audio = load_wav(&dir.join("voice.wav")).with_context(|| {
        format!(
            "could not load voice.wav in {} (made by `record`)",
            dir.display()
        )
    })?;
    let noise = analyse_noise(&noise_audio)?;
    let voice = analyse_voice(&voice_audio, &noise)
        .with_context(|| format!("analysing {}", dir.join("voice.wav").display()))?;
    let typing_path = dir.join("typing.wav");
    let typing = if typing_path.exists() {
        Some(analyse_typing(&load_wav(&typing_path)?, &noise)?)
    } else {
        None
    };
    Ok(summary_from(&noise, &voice, typing.as_ref(), config))
}

pub fn summary_from(
    noise: &NoiseProfile,
    voice: &VoiceProfile,
    typing: Option<&TypingProfile>,
    config: &Config,
) -> Summary {
    let target = config.eq.target();
    let reference = voice.spectrum.octave_db(1000.0);
    let tone_distance_db = reference.and_then(|r| {
        let diffs: Vec<f32> = FULL_EQ_BANDS
            .iter()
            .filter(|&&hz| (125.0..=8000.0).contains(&hz))
            .filter_map(|&hz| {
                voice
                    .spectrum
                    .octave_db(hz)
                    .map(|l| (l - r - target_at(&target, hz)).abs())
            })
            .collect();
        (!diffs.is_empty()).then(|| diffs.iter().sum::<f32>() / diffs.len() as f32)
    });
    let low_high_balance_db = match (
        voice.spectrum.band_db(
            63.0 / std::f32::consts::SQRT_2,
            250.0 * std::f32::consts::SQRT_2,
        ),
        voice.spectrum.band_db(
            2000.0 / std::f32::consts::SQRT_2,
            8000.0 * std::f32::consts::SQRT_2,
        ),
    ) {
        (Some(lo), Some(hi)) => Some(lo - hi),
        _ => None,
    };
    Summary {
        speech_db: voice.p50_db,
        loud_db: voice.p95_db,
        background_db: noise.p90_db,
        keyboard_db: typing.map(|t| t.click_db),
        tone_distance_db,
        low_high_balance_db,
        sibilance_db: voice.sibilance_db,
    }
}

fn fmt_opt(v: Option<f32>) -> String {
    v.map(|v| format!("{v:.1}")).unwrap_or_else(|| "-".into())
}

/// Side-by-side report, plus a verdict for each target the suggestion was aiming at.
pub fn report(before: &Summary, after: &Summary, config: &Config) -> String {
    let mut out = String::new();
    let row = |out: &mut String, name: &str, b: Option<f32>, a: Option<f32>, better: &str| {
        let change = match (b, a) {
            (Some(b), Some(a)) => format!("{:+.1}", a - b),
            _ => "-".into(),
        };
        out.push_str(&format!(
            "  {name:<26} {:>8} {:>8} {change:>8}   {better}\n",
            fmt_opt(b),
            fmt_opt(a)
        ));
    };
    out.push_str(&format!(
        "  {:<26} {:>8} {:>8} {:>8}\n",
        "Measure (dB)", "Before", "After", "Change"
    ));
    row(
        &mut out,
        "Typical speech level",
        Some(before.speech_db),
        Some(after.speech_db),
        "higher = louder",
    );
    row(
        &mut out,
        "Loud speech level",
        Some(before.loud_db),
        Some(after.loud_db),
        "should stay below -3",
    );
    row(
        &mut out,
        "Background when silent",
        Some(before.background_db),
        Some(after.background_db),
        "lower = quieter room",
    );
    row(
        &mut out,
        "Speech above background",
        Some(before.speech_db - before.background_db),
        Some(after.speech_db - after.background_db),
        "higher = cleaner",
    );
    row(
        &mut out,
        "Keyboard clicks",
        before.keyboard_db,
        after.keyboard_db,
        "lower = less typing heard",
    );
    row(
        &mut out,
        "Distance from target tone",
        before.tone_distance_db,
        after.tone_distance_db,
        "lower = closer to target",
    );
    row(
        &mut out,
        "Low vs high balance",
        before.low_high_balance_db,
        after.low_high_balance_db,
        "higher = fuller, lower = brighter",
    );
    row(
        &mut out,
        "Sibilance (\"s\" sounds)",
        before.sibilance_db,
        after.sibilance_db,
        "lower = softer s",
    );

    out.push_str("\nHow well the suggestion hit its targets (After)\n");
    let target = config.compressor.target_level_db;
    let check = |ok: bool| if ok { "OK  " } else { "MISS" };
    let level_ok = (after.speech_db - target).abs() <= 3.0;
    out.push_str(&format!(
        "  [{}] Loudness: typical speech {:.1} dBFS, target {:.0} (within 3 dB)\n",
        check(level_ok),
        after.speech_db,
        target
    ));
    let louder = after.speech_db >= before.speech_db - 1.0;
    out.push_str(&format!(
        "  [{}] Not quieter than before ({:+.1} dB)\n",
        check(louder),
        after.speech_db - before.speech_db
    ));
    out.push_str(&format!(
        "  [{}] No clipping: loud speech {:.1} dBFS (below -3)\n",
        check(after.loud_db < -3.0),
        after.loud_db
    ));
    if let Some(k) = after.keyboard_db {
        let hidden = k < after.background_db + 6.0 || k < after.speech_db - 25.0;
        out.push_str(&format!(
            "  [{}] Keyboard hidden while silent: clicks {:.1} dBFS vs background {:.1}\n",
            check(hidden),
            k,
            after.background_db
        ));
    }
    if let (Some(b), Some(a)) = (before.tone_distance_db, after.tone_distance_db) {
        let (mark, verdict) = if a < b - 0.5 {
            ("OK  ", "moved toward the target")
        } else if a > b + 0.5 {
            ("MISS", "moved away from the target")
        } else {
            ("SAME", "about the same distance from the target")
        };
        out.push_str(&format!(
            "  [{mark}] Tone {verdict} ({b:.1} -> {a:.1} dB away)\n"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(speech: f32, keyboard: Option<f32>) -> Summary {
        Summary {
            speech_db: speech,
            loud_db: speech + 8.0,
            background_db: -70.0,
            keyboard_db: keyboard,
            tone_distance_db: Some(3.0),
            low_high_balance_db: Some(10.0),
            sibilance_db: Some(-12.0),
        }
    }

    #[test]
    fn report_flags_quieter_after() {
        let config = Config::default();
        let text = report(
            &summary(-14.0, Some(-40.0)),
            &summary(-20.0, Some(-68.0)),
            &config,
        );
        assert!(text.contains("[MISS] Not quieter than before"));
        assert!(text.contains("[MISS] Loudness"));
        assert!(text.contains("[OK  ] Keyboard hidden"));
    }

    #[test]
    fn report_passes_on_target() {
        let config = Config::default();
        let text = report(&summary(-20.0, None), &summary(-14.5, None), &config);
        assert!(text.contains("[OK  ] Loudness"));
        assert!(text.contains("[OK  ] Not quieter"));
        assert!(!text.contains("Keyboard hidden"));
    }
}
