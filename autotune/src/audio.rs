//! Reading/writing WAV files and recording from a Windows input device.
//!
//! Recording only *reads* from an input device in normal shared mode. It does not change the
//! default device, its volume, or exclusive-mode settings, so the official GoXLR app (or the
//! GoXLR Utility) keeps working while it runs.

use anyhow::{Context, Result, anyhow, bail};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Mono audio at a given sample rate.
#[derive(Debug, Clone)]
pub struct Audio {
    pub samples: Vec<f32>,
    pub rate: u32,
}

impl Audio {
    pub fn seconds(&self) -> f32 {
        self.samples.len() as f32 / self.rate as f32
    }
}

/// Load a WAV file, mixing multiple channels down to mono.
pub fn load_wav(path: &Path) -> Result<Audio> {
    let mut reader = hound::WavReader::open(path)
        .with_context(|| format!("could not open {}", path.display()))?;
    let spec = reader.spec();
    if !(8_000..=384_000).contains(&spec.sample_rate) {
        bail!(
            "{} has a sample rate of {} Hz; expected 8000 Hz or more",
            path.display(),
            spec.sample_rate
        );
    }
    let channels = spec.channels.max(1) as usize;

    let interleaved: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 * scale))
                .collect::<Result<_, _>>()?
        }
    };

    let samples: Vec<f32> = interleaved
        .chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();

    if samples.is_empty() {
        bail!("{} contains no audio", path.display());
    }
    Ok(Audio {
        samples,
        rate: spec.sample_rate,
    })
}

/// Save mono audio as a 32-bit float WAV file.
pub fn save_wav(path: &Path, audio: &Audio) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: audio.rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .with_context(|| format!("could not create {}", path.display()))?;
    for &s in &audio.samples {
        writer.write_sample(s)?;
    }
    writer.finalize()?;
    Ok(())
}

/// Names of all recording devices Windows offers.
pub fn list_input_devices() -> Result<Vec<String>> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let host = cpal::default_host();
    let mut names = Vec::new();
    for device in host.input_devices()? {
        if let Ok(name) = device.name() {
            names.push(name);
        }
    }
    Ok(names)
}

/// Record `seconds` of audio from the first input device whose name contains `device_filter`
/// (case-insensitive), or from the default input device when no filter is given.
pub fn record(device_filter: Option<&str>, seconds: f32) -> Result<Audio> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = match device_filter {
        None => host
            .default_input_device()
            .ok_or_else(|| anyhow!("no default recording device found"))?,
        Some(filter) => {
            let wanted = filter.to_lowercase();
            host.input_devices()?
                .find(|d| {
                    d.name()
                        .map(|n| n.to_lowercase().contains(&wanted))
                        .unwrap_or(false)
                })
                .ok_or_else(|| {
                    anyhow!(
                        "no recording device matching \"{filter}\" (run `goxlr-autotune devices`)"
                    )
                })?
        }
    };

    let supported = device.default_input_config()?;
    let rate = supported.sample_rate().0;
    let channels = supported.channels() as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let buffer = Arc::new(Mutex::new(Vec::<f32>::with_capacity(
        (rate as f32 * seconds) as usize + rate as usize,
    )));

    let stream = match format {
        cpal::SampleFormat::F32 => build_stream::<f32>(&device, &config, channels, buffer.clone())?,
        cpal::SampleFormat::I16 => build_stream::<i16>(&device, &config, channels, buffer.clone())?,
        cpal::SampleFormat::I32 => build_stream::<i32>(&device, &config, channels, buffer.clone())?,
        cpal::SampleFormat::U16 => build_stream::<u16>(&device, &config, channels, buffer.clone())?,
        other => bail!("unsupported recording format {other:?}"),
    };

    stream.play()?;
    std::thread::sleep(Duration::from_secs_f32(seconds));
    drop(stream);

    let samples = std::mem::take(&mut *buffer.lock().unwrap());
    if samples.is_empty() {
        bail!("recorded no audio; is the device muted or in use exclusively by another app?");
    }
    Ok(Audio { samples, rate })
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    buffer: Arc<Mutex<Vec<f32>>>,
) -> Result<cpal::Stream>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;

    let stream = device.build_input_stream(
        config,
        move |data: &[T], _| {
            let mut out = buffer.lock().unwrap();
            for frame in data.chunks(channels.max(1)) {
                let sum: f32 = frame.iter().map(|s| s.to_sample::<f32>()).sum();
                out.push(sum / frame.len() as f32);
            }
        },
        |err| eprintln!("recording error: {err}"),
        None,
    )?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_round_trip_and_stereo_downmix() {
        let dir = std::env::temp_dir().join(format!("autotune-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let mono = dir.join("mono.wav");
        let audio = Audio {
            samples: vec![0.0, 0.5, -0.5, 0.25],
            rate: 48_000,
        };
        save_wav(&mono, &audio).unwrap();
        let loaded = load_wav(&mono).unwrap();
        assert_eq!(loaded.rate, 48_000);
        assert_eq!(loaded.samples, audio.samples);

        let stereo = dir.join("stereo.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&stereo, spec).unwrap();
        for _ in 0..10 {
            w.write_sample(16384i16).unwrap();
            w.write_sample(0i16).unwrap();
        }
        w.finalize().unwrap();
        let loaded = load_wav(&stereo).unwrap();
        assert_eq!(loaded.samples.len(), 10);
        assert!((loaded.samples[0] - 0.25).abs() < 1e-4);

        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;

    #[test]
    fn rejects_unrealistic_sample_rates() {
        let path = std::env::temp_dir().join(format!("autotune-rate-{}.wav", std::process::id()));
        save_wav(
            &path,
            &Audio {
                samples: vec![0.0; 5000],
                rate: 100,
            },
        )
        .unwrap();
        let err = load_wav(&path).unwrap_err().to_string();
        assert!(err.contains("sample rate"), "{err}");
        std::fs::remove_file(&path).ok();
    }
}
