use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use goxlr_autotune::{
    READING_SCRIPT, analysis, apply, audio, config::Config, config::Model, suggest,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "goxlr-autotune",
    version,
    about = "Measure your voice and background noise, then suggest GoXLR mic settings.",
    long_about = "Measure your voice and background noise, then suggest GoXLR mic settings.\n\n\
                  Recording and analysis never change anything on your GoXLR. Only `apply --yes` \
                  sends settings, and only to the GoXLR Utility (not the official app)."
)]
struct Cli {
    /// Config file to use (created by `init-config`). Defaults are used if it doesn't exist.
    #[arg(long, global = true, default_value = "autotune.toml")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Write a config file with all the defaults, ready to edit.
    InitConfig {
        /// Overwrite the config file if it already exists.
        #[arg(long)]
        force: bool,
    },
    /// List the recording devices Windows offers.
    Devices,
    /// Record background noise and your voice into a folder (noise.wav, voice.wav).
    Record {
        /// Folder to save noise.wav and voice.wav in.
        #[arg(long, default_value = "calibration")]
        out_dir: PathBuf,
    },
    /// Analyse recordings and print suggested settings. Changes nothing on the device.
    Analyse {
        /// Recording of the room with nobody speaking.
        #[arg(long, default_value = "calibration/noise.wav")]
        noise: PathBuf,
        /// Recording of you reading the script.
        #[arg(long, default_value = "calibration/voice.wav")]
        voice: PathBuf,
        /// Override the model from the config file.
        #[arg(long)]
        model: Option<Model>,
        /// Where to save the suggestion as JSON (used by `apply`).
        #[arg(long, default_value = "calibration/suggestion.json")]
        out: PathBuf,
    },
    /// Record, then analyse (the two steps above in one go).
    Calibrate {
        /// Folder to save the recordings and suggestion.json in.
        #[arg(long, default_value = "calibration")]
        out_dir: PathBuf,
    },
    /// Send a saved suggestion to the GoXLR Utility. Without --yes it only prints what it would send.
    Apply {
        /// Suggestion file saved by `analyse` or `calibrate`.
        #[arg(long, default_value = "calibration/suggestion.json")]
        settings: PathBuf,
        /// Serial number of the GoXLR (shown in the GoXLR Utility).
        #[arg(long)]
        serial: String,
        /// Actually send the settings. Close the official GoXLR app first.
        #[arg(long)]
        yes: bool,
    },
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::InitConfig { force } => {
            if cli.config.exists() && !force {
                bail!(
                    "{} already exists (use --force to overwrite)",
                    cli.config.display()
                );
            }
            std::fs::write(&cli.config, goxlr_autotune::config::DEFAULT_CONFIG_FILE)?;
            println!("Wrote {}", cli.config.display());
        }
        Command::Devices => {
            for name in audio::list_input_devices()? {
                println!("{name}");
            }
        }
        Command::Record { out_dir } => {
            let config = Config::load(&cli.config)?;
            record(&config, &out_dir)?;
        }
        Command::Analyse {
            noise,
            voice,
            model,
            out,
        } => {
            let mut config = Config::load(&cli.config)?;
            if let Some(model) = model {
                config.model = model;
            }
            analyse(&config, &noise, &voice, &out)?;
        }
        Command::Calibrate { out_dir } => {
            let config = Config::load(&cli.config)?;
            record(&config, &out_dir)?;
            analyse(
                &config,
                &out_dir.join("noise.wav"),
                &out_dir.join("voice.wav"),
                &out_dir.join("suggestion.json"),
            )?;
        }
        Command::Apply {
            settings,
            serial,
            yes,
        } => {
            let config = Config::load(&cli.config)?;
            let text = std::fs::read_to_string(&settings)
                .with_context(|| format!("could not read {}", settings.display()))?;
            let suggestion: suggest::Suggestion =
                serde_json::from_str(&text).with_context(|| {
                    format!("{} is not a valid suggestion file", settings.display())
                })?;
            let requests = apply::to_requests(&serial, &suggestion)?;
            if !yes {
                println!(
                    "Dry run: these requests would be sent to {}/api/command:",
                    config.daemon_url
                );
                for request in requests {
                    println!("  {request}");
                }
                println!("\nNothing was sent. Re-run with --yes to apply (GoXLR Utility only).");
                return Ok(());
            }
            let backup = settings.with_file_name("backup-before-apply.json");
            apply::apply(&config.daemon_url, &serial, &suggestion, &backup)?;
            println!("Applied. To undo, load your saved mic profile in the GoXLR Utility.");
        }
    }
    Ok(())
}

fn record(config: &Config, out_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(out_dir)?;
    let device = config.device.as_deref();
    println!(
        "Recording from: {}",
        device.unwrap_or("the default recording device")
    );

    println!(
        "\nStep 1 of 2: stay quiet for {:.0} seconds so the background noise can be measured.",
        config.noise_seconds
    );
    countdown(3);
    let noise = audio::record(device, config.noise_seconds)?;
    audio::save_wav(&out_dir.join("noise.wav"), &noise)?;

    println!(
        "\nStep 2 of 2: read these lines aloud at your normal volume. Keep going until it says stop ({:.0} s).\n",
        config.voice_seconds
    );
    for line in READING_SCRIPT {
        println!("  {line}");
    }
    println!();
    countdown(3);
    println!("Start reading now...");
    let voice = audio::record(device, config.voice_seconds)?;
    audio::save_wav(&out_dir.join("voice.wav"), &voice)?;
    println!("Stop. Saved recordings to {}", out_dir.display());
    Ok(())
}

fn analyse(config: &Config, noise_path: &Path, voice_path: &Path, out: &Path) -> Result<()> {
    let noise_audio = audio::load_wav(noise_path)?;
    let voice_audio = audio::load_wav(voice_path)?;
    if voice_audio.seconds() < 5.0 {
        bail!(
            "the voice recording is only {:.1} s; record at least 5 s",
            voice_audio.seconds()
        );
    }
    if noise_audio.rate != voice_audio.rate {
        eprintln!(
            "warning: the noise ({} Hz) and voice ({} Hz) recordings have different sample \
             rates; were they recorded on the same device?",
            noise_audio.rate, voice_audio.rate
        );
    }
    let noise = analysis::analyse_noise(&noise_audio)?;
    let voice = analysis::analyse_voice(&voice_audio, &noise)?;
    let suggestion = suggest::suggest(&noise, &voice, config);

    println!("{}", suggestion.report(&noise, &voice));
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(out, serde_json::to_string_pretty(&suggestion)?)?;
    println!("Saved suggestion to {}", out.display());
    Ok(())
}

fn countdown(seconds: u32) {
    for n in (1..=seconds).rev() {
        println!("  {n}...");
        std::thread::sleep(Duration::from_secs(1));
    }
}
