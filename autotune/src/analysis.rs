//! Measurements taken from the noise and voice recordings.

use crate::audio::Audio;
use anyhow::{Result, bail};
use rustfft::{FftPlanner, num_complex::Complex};
use serde::Serialize;

/// Quietest level we report, to avoid `-inf` from digital silence.
const FLOOR_DB: f32 = -120.0;
const FRAME_MS: f32 = 20.0;
const FFT_SIZE: usize = 4096;

#[derive(Debug, Clone, Serialize)]
pub struct NoiseProfile {
    /// Typical background level (median 20 ms frame, dBFS).
    pub median_db: f32,
    /// Louder background moments (90th percentile, dBFS). The gate is based on this.
    pub p90_db: f32,
    /// Mains hum frequency if a strong 50 or 60 Hz tone was found.
    pub hum_hz: Option<f32>,
    /// Average spectrum of the background, as power per FFT bin.
    #[serde(skip)]
    pub spectrum: Spectrum,
}

#[derive(Debug, Clone, Serialize)]
pub struct VoiceProfile {
    /// Share of the voice recording that contained speech (0–1).
    pub speech_fraction: f32,
    /// Quiet speech level (10th percentile of speech frames, dBFS).
    pub p10_db: f32,
    /// Typical speech level (median of speech frames, dBFS).
    pub p50_db: f32,
    /// Loud speech level (95th percentile of speech frames, dBFS).
    pub p95_db: f32,
    /// Typical pitch of the voice, if it could be detected (Hz).
    pub pitch_hz: Option<f32>,
    /// Energy in the "harsh s" range (5–9 kHz) relative to 1–4 kHz (dB).
    pub sibilance_db: Option<f32>,
    /// Average spectrum of the speech, as power per FFT bin.
    #[serde(skip)]
    pub spectrum: Spectrum,
}

#[derive(Debug, Clone, Default)]
pub struct Spectrum {
    pub power: Vec<f32>,
    pub bin_hz: f32,
}

impl Spectrum {
    /// Total power between `lo` and `hi` Hz, in dB. `None` if the range is above Nyquist.
    pub fn band_db(&self, lo: f32, hi: f32) -> Option<f32> {
        let nyquist = self.bin_hz * (self.power.len().saturating_sub(1)) as f32;
        if self.power.is_empty() || lo >= nyquist * 0.95 {
            return None;
        }
        let start = ((lo / self.bin_hz).ceil() as usize).max(1);
        let end = ((hi.min(nyquist) / self.bin_hz).floor() as usize).min(self.power.len() - 1);
        if end < start {
            // Band narrower than one bin: use the nearest bin.
            let bin = ((lo + hi) / 2.0 / self.bin_hz).round() as usize;
            return self.power.get(bin).map(|&p| to_db(p));
        }
        Some(to_db(self.power[start..=end].iter().sum()))
    }

    /// Octave-band level centred on `hz` (pink noise reads flat across bands).
    pub fn octave_db(&self, hz: f32) -> Option<f32> {
        let half = std::f32::consts::SQRT_2;
        self.band_db(hz / half, hz * half)
    }
}

pub fn to_db(power: f32) -> f32 {
    if power <= 0.0 {
        FLOOR_DB
    } else {
        (10.0 * power.log10()).max(FLOOR_DB)
    }
}

/// RMS level of each 20 ms frame in dBFS.
pub fn frame_levels(audio: &Audio) -> Vec<f32> {
    let frame = ((audio.rate as f32 * FRAME_MS / 1000.0) as usize).max(1);
    audio
        .samples
        .chunks(frame)
        .filter(|c| c.len() == frame)
        .map(|c| to_db(c.iter().map(|s| s * s).sum::<f32>() / frame as f32))
        .collect()
}

/// Value at percentile `p` (0–100) of `values`. Panics on an empty slice.
pub fn percentile(values: &[f32], p: f32) -> f32 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let idx = ((p / 100.0) * (sorted.len() - 1) as f32).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

pub fn analyse_noise(audio: &Audio) -> Result<NoiseProfile> {
    let levels = frame_levels(audio);
    if levels.len() < 10 {
        bail!("noise recording is too short (need at least 0.2 seconds)");
    }
    let spectrum = average_spectrum(audio, |_| true);
    Ok(NoiseProfile {
        median_db: percentile(&levels, 50.0),
        p90_db: percentile(&levels, 90.0),
        hum_hz: detect_hum(&spectrum),
        spectrum,
    })
}

pub fn analyse_voice(audio: &Audio, noise: &NoiseProfile) -> Result<VoiceProfile> {
    let levels = frame_levels(audio);
    if levels.is_empty() {
        bail!("voice recording is too short");
    }
    // A frame counts as speech when it is clearly above the background noise.
    let threshold = (noise.p90_db + 10.0).max(-70.0);
    let active: Vec<bool> = levels.iter().map(|&l| l > threshold).collect();
    let speech: Vec<f32> = levels.iter().copied().filter(|&l| l > threshold).collect();

    let speech_seconds = speech.len() as f32 * FRAME_MS / 1000.0;
    if speech_seconds < 1.0 {
        bail!(
            "no clear speech found in the voice recording ({speech_seconds:.1} s above the noise). \
             Check the right device was recorded and speak at your normal volume."
        );
    }

    let frame_len = ((audio.rate as f32 * FRAME_MS / 1000.0) as usize).max(1);
    let spectrum = average_spectrum(audio, |start| {
        // Use FFT windows whose middle falls in a speech frame.
        let mid = (start + FFT_SIZE / 2) / frame_len;
        active.get(mid).copied().unwrap_or(false)
    });

    let sibilance_db = match (
        spectrum.band_db(5000.0, 9000.0),
        spectrum.band_db(1000.0, 4000.0),
    ) {
        (Some(s), Some(m)) if audio.rate >= 20_000 => Some(s - m),
        _ => None,
    };

    Ok(VoiceProfile {
        speech_fraction: speech.len() as f32 / levels.len() as f32,
        p10_db: percentile(&speech, 10.0),
        p50_db: percentile(&speech, 50.0),
        p95_db: percentile(&speech, 95.0),
        pitch_hz: detect_pitch(audio, &active, frame_len),
        sibilance_db,
        spectrum,
    })
}

/// Average power spectrum over the FFT windows for which `use_window(start_sample)` is true.
fn average_spectrum(audio: &Audio, use_window: impl Fn(usize) -> bool) -> Spectrum {
    let bins = FFT_SIZE / 2 + 1;
    let bin_hz = audio.rate as f32 / FFT_SIZE as f32;
    if audio.samples.len() < FFT_SIZE {
        return Spectrum {
            power: vec![0.0; bins],
            bin_hz,
        };
    }

    let fft = FftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
    let window: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FFT_SIZE as f32).cos())
        .collect();
    // Normalise so a full-scale sine reads about 0 dB.
    let norm = 4.0 / (window.iter().sum::<f32>().powi(2));

    let mut power = vec![0.0f32; bins];
    let mut count = 0usize;
    let mut buf = vec![Complex::new(0.0, 0.0); FFT_SIZE];
    let mut start = 0;
    while start + FFT_SIZE <= audio.samples.len() {
        if use_window(start) {
            for (i, b) in buf.iter_mut().enumerate() {
                *b = Complex::new(audio.samples[start + i] * window[i], 0.0);
            }
            fft.process(&mut buf);
            for (p, b) in power.iter_mut().zip(&buf) {
                *p += b.norm_sqr() * norm;
            }
            count += 1;
        }
        start += FFT_SIZE / 2;
    }
    if count > 0 {
        power.iter_mut().for_each(|p| *p /= count as f32);
    }
    Spectrum { power, bin_hz }
}

/// Look for a strong mains-hum tone at 50 or 60 Hz in the noise.
fn detect_hum(spectrum: &Spectrum) -> Option<f32> {
    if spectrum.power.iter().all(|&p| p == 0.0) {
        return None;
    }
    // Median level between 20 and 300 Hz as the reference.
    let lo = (20.0 / spectrum.bin_hz) as usize;
    let hi = ((300.0 / spectrum.bin_hz) as usize).min(spectrum.power.len() - 1);
    // Need a few reference bins and room around 60 Hz; very low sample rates can't do this.
    if hi < lo + 4 || (61.0 / spectrum.bin_hz) as usize + 2 >= spectrum.power.len() {
        return None;
    }
    let reference: Vec<f32> = spectrum.power[lo..=hi].iter().map(|&p| to_db(p)).collect();
    let median = percentile(&reference, 50.0);

    [50.0f32, 60.0]
        .into_iter()
        .map(|hz| {
            let bin = (hz / spectrum.bin_hz).round() as usize;
            let peak = spectrum.power[bin.saturating_sub(1)..=bin + 1]
                .iter()
                .copied()
                .fold(0.0, f32::max);
            (hz, to_db(peak) - median)
        })
        .filter(|&(_, above)| above > 15.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(hz, _)| hz)
}

/// Median pitch over speech frames, using autocorrelation on audio decimated to about 12 kHz.
fn detect_pitch(audio: &Audio, active: &[bool], frame_len: usize) -> Option<f32> {
    let factor = ((audio.rate as f32 / 12_000.0).round() as usize).max(1);
    let rate = audio.rate as f32 / factor as f32;
    let decimated: Vec<f32> = audio
        .samples
        .chunks(factor)
        .map(|c| c.iter().sum::<f32>() / c.len() as f32)
        .collect();

    let window = (rate * 0.04) as usize; // 40 ms
    let min_lag = (rate / 400.0) as usize;
    let max_lag = (rate / 60.0) as usize;
    let step = frame_len / factor;
    if step == 0 || window <= max_lag {
        return None;
    }

    let mut pitches = Vec::new();
    for (i, _) in active.iter().enumerate().filter(|(_, a)| **a).step_by(2) {
        let start = i * step;
        if start + window + max_lag > decimated.len() {
            break;
        }
        let x = &decimated[start..start + window + max_lag];
        let energy: f32 = x[..window].iter().map(|s| s * s).sum();
        if energy <= 1e-9 {
            continue;
        }
        let corr_at = |lag: usize| {
            let corr: f32 = (0..window).map(|n| x[n] * x[n + lag]).sum();
            let lagged: f32 = x[lag..lag + window].iter().map(|s| s * s).sum();
            corr / (energy * lagged).sqrt().max(1e-9)
        };
        let mut corrs = vec![0.0f32; max_lag + 1];
        let mut best = (0usize, 0.0f32);
        for (lag, c) in corrs.iter_mut().enumerate().skip(min_lag) {
            *c = corr_at(lag);
            if *c > best.1 {
                best = (lag, *c);
            }
        }
        // A periodic signal also correlates at twice its period, which reads as an octave too
        // low. Prefer the shortest period that correlates almost as well as the best one.
        let mut divisor = 4;
        while divisor >= 2 {
            let lag = best.0 / divisor;
            if lag >= min_lag {
                let local = (lag.saturating_sub(1).max(min_lag)..=(lag + 1).min(max_lag))
                    .max_by(|&a, &b| corrs[a].total_cmp(&corrs[b]))
                    .unwrap_or(lag);
                if corrs[local] > 0.9 * best.1 {
                    best = (local, corrs[local]);
                    break;
                }
            }
            divisor -= 1;
        }
        if best.1 > 0.6 {
            pitches.push(rate / best.0 as f32);
        }
        if pitches.len() >= 200 {
            break;
        }
    }
    if pitches.len() < 5 {
        return None;
    }
    Some(percentile(&pitches, 50.0))
}

/// Keyboard noise heard by the mic while typing without speaking.
#[derive(Debug, Clone, Serialize)]
pub struct TypingProfile {
    /// Level of the louder key clicks (98th percentile of 20 ms frames, dBFS).
    pub click_db: f32,
    /// Share of the typing recording where clicks rose clearly above the background (0–1).
    pub click_fraction: f32,
}

impl TypingProfile {
    /// Whether the keyboard was clearly audible above the background noise.
    pub fn audible(&self, noise: &NoiseProfile) -> bool {
        self.click_db > noise.p90_db + 6.0 && self.click_fraction > 0.01
    }
}

pub fn analyse_typing(audio: &Audio, noise: &NoiseProfile) -> Result<TypingProfile> {
    let levels = frame_levels(audio);
    if levels.len() < 50 {
        bail!("typing recording is too short (need at least 1 second)");
    }
    let above = levels.iter().filter(|&&l| l > noise.p90_db + 6.0).count();
    Ok(TypingProfile {
        click_db: percentile(&levels, 98.0),
        click_fraction: above as f32 / levels.len() as f32,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Deterministic white noise at roughly `db` dBFS RMS.
    pub fn noise(rate: u32, seconds: f32, db: f32, seed: u32) -> Vec<f32> {
        let amp = 10f32.powf(db / 20.0) * 3f32.sqrt();
        let mut state = seed.wrapping_mul(747_796_405).wrapping_add(1);
        (0..(rate as f32 * seconds) as usize)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
            })
            .collect()
    }

    /// Speech-like signal: a harmonic tone at `pitch` Hz, switched on and off in bursts.
    pub fn speechlike(rate: u32, seconds: f32, pitch: f32, db: f32) -> Vec<f32> {
        let amp = 10f32.powf(db / 20.0);
        (0..(rate as f32 * seconds) as usize)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let on = (t * 2.0).fract() < 0.7; // 350 ms on, 150 ms off
                let loud = if (t * 0.5).fract() < 0.5 { 1.0 } else { 0.4 };
                let tone: f32 = (1..=8)
                    .map(|h| (2.0 * std::f32::consts::PI * pitch * h as f32 * t).sin() / h as f32)
                    .sum();
                if on { tone * amp * loud * 0.6 } else { 0.0 }
            })
            .collect()
    }

    pub fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
        a.iter().zip(b).map(|(x, y)| x + y).collect()
    }

    #[test]
    fn noise_floor_matches_generated_level() {
        let audio = Audio {
            samples: noise(48_000, 3.0, -60.0, 1),
            rate: 48_000,
        };
        let profile = analyse_noise(&audio).unwrap();
        assert!(
            (profile.median_db + 60.0).abs() < 1.5,
            "{}",
            profile.median_db
        );
        assert!(profile.hum_hz.is_none());
    }

    #[test]
    fn detects_60hz_hum() {
        let rate = 48_000;
        let mut samples = noise(rate, 3.0, -70.0, 2);
        for (i, s) in samples.iter_mut().enumerate() {
            *s += 0.01 * (2.0 * std::f32::consts::PI * 60.0 * i as f32 / rate as f32).sin();
        }
        let profile = analyse_noise(&Audio { samples, rate }).unwrap();
        assert_eq!(profile.hum_hz, Some(60.0));
    }

    #[test]
    fn voice_levels_and_pitch() {
        let rate = 48_000;
        let bg = noise(rate, 10.0, -65.0, 3);
        let noise_profile = analyse_noise(&Audio {
            samples: bg[..rate as usize * 3].to_vec(),
            rate,
        })
        .unwrap();
        let voice = mix(&speechlike(rate, 10.0, 140.0, -20.0), &bg);
        let profile = analyse_voice(
            &Audio {
                samples: voice,
                rate,
            },
            &noise_profile,
        )
        .unwrap();

        assert!(profile.speech_fraction > 0.5 && profile.speech_fraction < 0.8);
        assert!(profile.p10_db < profile.p50_db && profile.p50_db <= profile.p95_db);
        assert!(
            profile.p95_db > -30.0 && profile.p95_db < -15.0,
            "{}",
            profile.p95_db
        );
        let pitch = profile.pitch_hz.expect("pitch should be found");
        assert!((pitch - 140.0).abs() < 8.0, "{pitch}");
    }

    /// Short loud clicks every 150 ms, like typing.
    pub fn typing(rate: u32, seconds: f32, click_db: f32, bg: &[f32]) -> Vec<f32> {
        let amp = 10f32.powf(click_db / 20.0) * 2.0;
        let period = (rate as f32 * 0.15) as usize;
        let click = (rate as f32 * 0.008) as usize;
        let clicks = noise(rate, seconds, 0.0, 11);
        (0..(rate as f32 * seconds) as usize)
            .map(|i| {
                bg[i % bg.len()]
                    + if i % period < click {
                        clicks[i] * amp
                    } else {
                        0.0
                    }
            })
            .collect()
    }

    #[test]
    fn typing_clicks_are_measured() {
        let rate = 48_000;
        let bg = noise(rate, 3.0, -65.0, 12);
        let n = analyse_noise(&Audio {
            samples: bg.clone(),
            rate,
        })
        .unwrap();
        let t = analyse_typing(
            &Audio {
                samples: typing(rate, 5.0, -35.0, &bg),
                rate,
            },
            &n,
        )
        .unwrap();
        assert!(t.audible(&n));
        assert!(t.click_db > -45.0 && t.click_db < -25.0, "{}", t.click_db);

        let quiet = analyse_typing(
            &Audio {
                samples: bg.repeat(2),
                rate,
            },
            &n,
        )
        .unwrap();
        assert!(!quiet.audible(&n));
    }

    #[test]
    fn silence_is_rejected_as_voice() {
        let rate = 48_000;
        let bg = noise(rate, 5.0, -65.0, 4);
        let noise_profile = analyse_noise(&Audio {
            samples: bg.clone(),
            rate,
        })
        .unwrap();
        assert!(analyse_voice(&Audio { samples: bg, rate }, &noise_profile).is_err());
    }
}

#[cfg(test)]
mod pitch_tests {
    use super::tests::*;
    use super::*;

    #[test]
    fn higher_voices_are_not_read_an_octave_low() {
        let rate = 48_000;
        for pitch in [110.0f32, 165.0, 220.0] {
            let bg = noise(rate, 6.0, -70.0, 41);
            let n = analyse_noise(&Audio {
                samples: bg[..rate as usize * 2].to_vec(),
                rate,
            })
            .unwrap();
            let v = analyse_voice(
                &Audio {
                    samples: mix(&speechlike(rate, 6.0, pitch, -20.0), &bg),
                    rate,
                },
                &n,
            )
            .unwrap();
            let found = v.pitch_hz.unwrap();
            assert!(
                (found - pitch).abs() < pitch * 0.06,
                "{pitch} Hz read as {found} Hz"
            );
        }
    }
}
