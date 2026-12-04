//! End-to-end tests of the command-line tool using generated WAV files.
//! These never record audio and never contact a device.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_goxlr-autotune"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("autotune-cli-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_wav(path: &Path, rate: u32, samples: &[f32]) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
            .unwrap();
    }
    w.finalize().unwrap();
}

fn noise(rate: u32, seconds: f32, amp: f32) -> Vec<f32> {
    let mut state = 12345u32;
    (0..(rate as f32 * seconds) as usize)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
        })
        .collect()
}

fn voice(rate: u32, seconds: f32) -> Vec<f32> {
    let bg = noise(rate, seconds, 0.001);
    (0..bg.len())
        .map(|i| {
            let t = i as f32 / rate as f32;
            let on = (t * 2.0).fract() < 0.7;
            let tone: f32 = (1..=10)
                .map(|h| (2.0 * std::f32::consts::PI * 130.0 * h as f32 * t).sin() / h as f32)
                .sum();
            bg[i] + if on { tone * 0.05 } else { 0.0 }
        })
        .collect()
}

#[test]
fn analyse_then_dry_run_apply() {
    let dir = temp_dir("ok");
    let rate = 48_000;
    write_wav(&dir.join("noise.wav"), rate, &noise(rate, 3.0, 0.001));
    write_wav(&dir.join("voice.wav"), rate, &voice(rate, 8.0));
    let out = dir.join("suggestion.json");

    let result = bin()
        .args([
            "--config",
            dir.join("none.toml").to_str().unwrap(),
            "analyse",
        ])
        .args(["--noise", dir.join("noise.wav").to_str().unwrap()])
        .args(["--voice", dir.join("voice.wav").to_str().unwrap()])
        .args(["--out", out.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(stdout.contains("Noise gate"));
    assert!(out.exists());

    // Without --yes, apply must only print and must not try to contact the daemon.
    let result = bin()
        .args(["--config", dir.join("none.toml").to_str().unwrap(), "apply"])
        .args(["--settings", out.to_str().unwrap(), "--serial", "TEST"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success());
    assert!(stdout.contains("Nothing was sent"));
    assert!(stdout.contains("SetGateThreshold"));
    assert!(!dir.join("backup-before-apply.json").exists());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn bad_inputs_fail_cleanly() {
    let dir = temp_dir("bad");
    let rate = 48_000;
    write_wav(&dir.join("noise.wav"), rate, &noise(rate, 3.0, 0.001));
    write_wav(&dir.join("silent.wav"), rate, &noise(rate, 8.0, 0.001));
    std::fs::write(dir.join("bad.toml"), "voice_seconds = \"lots\"").unwrap();

    let cases: Vec<Vec<String>> = vec![
        // Missing file.
        vec![
            "analyse".into(),
            "--noise".into(),
            dir.join("missing.wav").display().to_string(),
        ],
        // No speech in the voice file.
        vec![
            "analyse".into(),
            "--noise".into(),
            dir.join("noise.wav").display().to_string(),
            "--voice".into(),
            dir.join("silent.wav").display().to_string(),
            "--out".into(),
            dir.join("s.json").display().to_string(),
        ],
    ];
    for args in cases {
        let result = bin()
            .args(["--config", dir.join("none.toml").to_str().unwrap()])
            .args(&args)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "{args:?} should fail");
        assert!(stderr.starts_with("error:"), "{args:?}: {stderr}");
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
    }

    let result = bin()
        .args([
            "--config",
            dir.join("bad.toml").to_str().unwrap(),
            "analyse",
        ])
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("not valid"));

    std::fs::remove_dir_all(&dir).ok();
}
