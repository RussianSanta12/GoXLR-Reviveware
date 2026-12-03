//! Sending a suggestion to the GoXLR **Utility** daemon (not the official TC-Helicon app).
//!
//! Safety:
//! - Nothing is sent unless the caller passes `confirmed = true` (`--yes` on the command line).
//! - Only the daemon's public HTTP API is used: no USB access, drivers or firmware.
//! - Before sending, the daemon's full status is saved to a backup file.

use crate::config::Model;
use crate::suggest::{
    COMP_ATTACK_MS, COMP_RATIOS, COMP_RELEASE_MS, GATE_TIMES_MS, Suggestion, nearest_index,
};
use anyhow::{Context, Result, anyhow, bail};
use goxlr_ipc::{DaemonRequest, GoXLRCommand};
use goxlr_types::{
    CompressorAttackTime as Attack, CompressorRatio as Ratio, CompressorReleaseTime as Release,
    EqFrequencies as Eq, GateTimes as Gt, MiniEqFrequencies as MiniEq,
};
use std::path::Path;

const GATE_TIMES: [Gt; 46] = [
    Gt::Gate10ms,
    Gt::Gate20ms,
    Gt::Gate30ms,
    Gt::Gate40ms,
    Gt::Gate50ms,
    Gt::Gate60ms,
    Gt::Gate70ms,
    Gt::Gate80ms,
    Gt::Gate90ms,
    Gt::Gate100ms,
    Gt::Gate110ms,
    Gt::Gate120ms,
    Gt::Gate130ms,
    Gt::Gate140ms,
    Gt::Gate150ms,
    Gt::Gate160ms,
    Gt::Gate170ms,
    Gt::Gate180ms,
    Gt::Gate190ms,
    Gt::Gate200ms,
    Gt::Gate250ms,
    Gt::Gate300ms,
    Gt::Gate350ms,
    Gt::Gate400ms,
    Gt::Gate450ms,
    Gt::Gate500ms,
    Gt::Gate550ms,
    Gt::Gate600ms,
    Gt::Gate650ms,
    Gt::Gate700ms,
    Gt::Gate750ms,
    Gt::Gate800ms,
    Gt::Gate850ms,
    Gt::Gate900ms,
    Gt::Gate950ms,
    Gt::Gate1000ms,
    Gt::Gate1100ms,
    Gt::Gate1200ms,
    Gt::Gate1300ms,
    Gt::Gate1400ms,
    Gt::Gate1500ms,
    Gt::Gate1600ms,
    Gt::Gate1700ms,
    Gt::Gate1800ms,
    Gt::Gate1900ms,
    Gt::Gate2000ms,
];
const RATIOS: [Ratio; 14] = [
    Ratio::Ratio1_0,
    Ratio::Ratio1_1,
    Ratio::Ratio1_2,
    Ratio::Ratio1_4,
    Ratio::Ratio1_6,
    Ratio::Ratio1_8,
    Ratio::Ratio2_0,
    Ratio::Ratio2_5,
    Ratio::Ratio3_2,
    Ratio::Ratio4_0,
    Ratio::Ratio5_6,
    Ratio::Ratio8_0,
    Ratio::Ratio16_0,
    Ratio::Ratio32_0,
];
const ATTACKS: [Attack; 20] = [
    Attack::Comp0ms,
    Attack::Comp2ms,
    Attack::Comp3ms,
    Attack::Comp4ms,
    Attack::Comp5ms,
    Attack::Comp6ms,
    Attack::Comp7ms,
    Attack::Comp8ms,
    Attack::Comp9ms,
    Attack::Comp10ms,
    Attack::Comp12ms,
    Attack::Comp14ms,
    Attack::Comp16ms,
    Attack::Comp18ms,
    Attack::Comp20ms,
    Attack::Comp23ms,
    Attack::Comp26ms,
    Attack::Comp30ms,
    Attack::Comp35ms,
    Attack::Comp40ms,
];
const RELEASES: [Release; 20] = [
    Release::Comp0ms,
    Release::Comp15ms,
    Release::Comp25ms,
    Release::Comp35ms,
    Release::Comp45ms,
    Release::Comp55ms,
    Release::Comp65ms,
    Release::Comp75ms,
    Release::Comp85ms,
    Release::Comp100ms,
    Release::Comp115ms,
    Release::Comp140ms,
    Release::Comp170ms,
    Release::Comp230ms,
    Release::Comp340ms,
    Release::Comp680ms,
    Release::Comp1000ms,
    Release::Comp1500ms,
    Release::Comp2000ms,
    Release::Comp3000ms,
];

fn full_band(hz: f32) -> Option<Eq> {
    Some(match hz as u32 {
        31 => Eq::Equalizer31Hz,
        63 => Eq::Equalizer63Hz,
        125 => Eq::Equalizer125Hz,
        250 => Eq::Equalizer250Hz,
        500 => Eq::Equalizer500Hz,
        1000 => Eq::Equalizer1KHz,
        2000 => Eq::Equalizer2KHz,
        4000 => Eq::Equalizer4KHz,
        8000 => Eq::Equalizer8KHz,
        16000 => Eq::Equalizer16KHz,
        _ => return None,
    })
}

fn mini_band(hz: f32) -> Option<MiniEq> {
    Some(match hz as u32 {
        90 => MiniEq::Equalizer90Hz,
        250 => MiniEq::Equalizer250Hz,
        500 => MiniEq::Equalizer500Hz,
        1000 => MiniEq::Equalizer1KHz,
        3000 => MiniEq::Equalizer3KHz,
        8000 => MiniEq::Equalizer8KHz,
        _ => return None,
    })
}

/// The GoXLR Utility commands that apply `s`. Values are clamped again here as a last line
/// of defence, in case a hand-edited settings file is loaded.
pub fn to_commands(s: &Suggestion) -> Result<Vec<GoXLRCommand>> {
    let mut cmds = vec![
        GoXLRCommand::SetGateActive(s.gate.enabled),
        GoXLRCommand::SetGateThreshold(s.gate.threshold_db.clamp(-59, 0)),
        GoXLRCommand::SetGateAttenuation(s.gate.attenuation_percent.min(100)),
        GoXLRCommand::SetGateAttack(
            GATE_TIMES[nearest_index(&GATE_TIMES_MS, s.gate.attack_ms as f32)],
        ),
        GoXLRCommand::SetGateRelease(
            GATE_TIMES[nearest_index(&GATE_TIMES_MS, s.gate.release_ms as f32)],
        ),
        GoXLRCommand::SetCompressorThreshold(s.compressor.threshold_db.clamp(-40, 0)),
        GoXLRCommand::SetCompressorRatio(RATIOS[nearest_index(&COMP_RATIOS, s.compressor.ratio)]),
        GoXLRCommand::SetCompressorAttack(
            ATTACKS[nearest_index(&COMP_ATTACK_MS, s.compressor.attack_ms as f32)],
        ),
        GoXLRCommand::SetCompressorReleaseTime(
            RELEASES[nearest_index(&COMP_RELEASE_MS, s.compressor.release_ms as f32)],
        ),
        GoXLRCommand::SetCompressorMakeupGain(s.compressor.makeup_db.clamp(-6, 24)),
    ];
    for band in &s.eq {
        let gain = band.gain_db.clamp(-9, 9);
        let cmd = match s.model {
            Model::Full => full_band(band.freq_hz).map(|f| GoXLRCommand::SetEqGain(f, gain)),
            Model::Mini => mini_band(band.freq_hz).map(|f| GoXLRCommand::SetEqMiniGain(f, gain)),
        };
        cmds.push(cmd.ok_or_else(|| {
            anyhow!(
                "{} Hz is not an EQ band on the {:?} model",
                band.freq_hz,
                s.model
            )
        })?);
    }
    cmds.push(GoXLRCommand::SetDeeser(s.deesser_percent.min(100)));
    Ok(cmds)
}

/// The JSON requests that would be POSTed to the daemon.
pub fn to_requests(serial: &str, s: &Suggestion) -> Result<Vec<serde_json::Value>> {
    to_commands(s)?
        .into_iter()
        .map(|c| {
            Ok(serde_json::to_value(DaemonRequest::Command(
                serial.to_string(),
                c,
            ))?)
        })
        .collect()
}

/// Send the suggestion to the GoXLR Utility daemon at `url`. Saves a status backup first.
pub fn apply(url: &str, serial: &str, s: &Suggestion, backup: &Path) -> Result<()> {
    let url = url.trim_end_matches('/');
    let status: serde_json::Value = ureq::get(&format!("{url}/api/get-devices"))
        .call()
        .with_context(|| {
            format!(
                "could not reach the GoXLR Utility at {url}. `apply` only works with the GoXLR \
                 Utility running (and the official app closed). If you use the official app, \
                 enter the suggested values there by hand instead."
            )
        })?
        .into_json()?;

    let mixers = status.get("mixers").and_then(|m| m.as_object());
    if !mixers.is_some_and(|m| m.contains_key(serial)) {
        let known: Vec<&String> = mixers.map(|m| m.keys().collect()).unwrap_or_default();
        bail!("no GoXLR with serial \"{serial}\" is connected to the Utility (found: {known:?})");
    }

    std::fs::write(backup, serde_json::to_string_pretty(&status)?)
        .with_context(|| format!("could not write backup {}", backup.display()))?;
    println!("Saved the current device status to {}", backup.display());

    for request in to_requests(serial, s)? {
        let response: serde_json::Value = ureq::post(&format!("{url}/api/command"))
            .send_json(&request)?
            .into_json()?;
        if let Some(err) = response.get("Error") {
            bail!("the GoXLR Utility rejected {request}: {err}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::suggest::{Compressor, EqBand, FULL_EQ_BANDS, Gate, MINI_EQ_BANDS};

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
                threshold_db: -45,
                attenuation_percent: 80,
                attack_ms: 10,
                release_ms: 200,
            },
            compressor: Compressor {
                threshold_db: -20,
                ratio: 3.2,
                attack_ms: 5,
                release_ms: 100,
                makeup_db: 4,
            },
            eq: bands
                .iter()
                .map(|&f| EqBand {
                    freq_hz: f,
                    gain_db: 2,
                })
                .collect(),
            deesser_percent: 30,
            notes: vec![],
        }
    }

    #[test]
    fn json_matches_daemon_format() {
        let reqs = to_requests("S123", &sample(Model::Full)).unwrap();
        assert_eq!(reqs.len(), 10 + 10 + 1);
        assert_eq!(
            reqs[1],
            serde_json::json!({ "Command": ["S123", { "SetGateThreshold": -45 }] })
        );
        assert!(
            reqs.iter()
                .any(|r| r["Command"][1]["SetEqGain"] == serde_json::json!(["Equalizer16KHz", 2]))
        );
    }

    #[test]
    fn mini_uses_mini_eq_commands() {
        let reqs = to_requests("S1", &sample(Model::Mini)).unwrap();
        assert!(
            reqs.iter()
                .any(|r| r["Command"][1].get("SetEqMiniGain").is_some())
        );
        assert!(
            reqs.iter()
                .all(|r| r["Command"][1].get("SetEqGain").is_none())
        );
    }

    #[test]
    fn hand_edited_values_are_clamped() {
        let mut s = sample(Model::Full);
        s.gate.threshold_db = 50;
        s.compressor.makeup_db = 100;
        s.eq[0].gain_db = -100;
        s.deesser_percent = 250;
        let reqs = to_requests("S", &s).unwrap();
        assert_eq!(reqs[1]["Command"][1]["SetGateThreshold"], 0);
        assert_eq!(reqs[9]["Command"][1]["SetCompressorMakeupGain"], 24);
        assert_eq!(reqs[10]["Command"][1]["SetEqGain"][1], -9);
        assert_eq!(reqs[20]["Command"][1]["SetDeeser"], 100);
    }

    #[test]
    fn wrong_band_for_model_is_an_error() {
        let mut s = sample(Model::Mini);
        s.eq[0].freq_hz = 31.0;
        assert!(to_commands(&s).is_err());
    }
}
