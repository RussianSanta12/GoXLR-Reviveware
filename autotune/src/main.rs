use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use goxlr_autotune::config::{Config, DEFAULT_CONFIG_FILE, Model, Tone};
use goxlr_autotune::{READING_SCRIPT, analysis, apply, audio, compare, profile, suggest};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "goxlr-autotune",
    version,
    about = "Measure your voice, background noise and keyboard, then suggest GoXLR mic settings.",
    long_about = "Measure your voice, background noise and keyboard, then suggest GoXLR mic settings.\n\n\
                  Recording, analysis and export-profile never change anything on your GoXLR. \
                  export-profile writes a NEW mic profile file that you load yourself in the GoXLR \
                  app. Only `apply --yes` sends settings, and only to the GoXLR Utility."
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
    /// Record background noise, your voice and your keyboard into a folder.
    Record {
        /// Folder to save noise.wav, voice.wav and typing.wav in.
        #[arg(long, default_value = "calibration")]
        out_dir: PathBuf,
    },
    /// Analyse recordings and print suggested settings. Changes nothing on the device.
    Analyse {
        /// Folder made by `record` (noise.wav, voice.wav, optional typing.wav).
        #[arg(long, default_value = "calibration")]
        dir: PathBuf,
        /// Override the model from the config file.
        #[arg(long)]
        model: Option<Model>,
        /// Override the tone from the config file.
        #[arg(long)]
        tone: Option<Tone>,
        /// Where to save the suggestion (default: suggestion.json in the folder).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Record, then analyse (the two steps above in one go).
    Calibrate {
        /// Folder to save the recordings and suggestion.json in.
        #[arg(long, default_value = "calibration")]
        out_dir: PathBuf,
    },
    /// List the mic profiles in your GoXLR MicProfiles folder.
    ListProfiles {
        /// MicProfiles folder (found automatically if not given).
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Save a suggestion as a NEW mic profile, starting from one of your existing profiles.
    ExportProfile {
        /// Existing mic profile to start from: a name from `list-profiles`, or a file path.
        /// Settings the suggestion doesn't cover (mic type, gain...) are copied from it.
        #[arg(long)]
        base: String,
        /// Name for the new profile. An existing profile with this name is never overwritten.
        #[arg(long, default_value = "Autotune")]
        name: String,
        /// Suggestion file saved by `analyse` or `calibrate`.
        #[arg(long, default_value = "calibration/suggestion.json")]
        settings: PathBuf,
        /// MicProfiles folder (found automatically if not given).
        #[arg(long)]
        dir: Option<PathBuf>,
    },
    /// Compare a recording made with your old profile against one made with the new profile.
    Compare {
        /// Folder recorded with `record` while the OLD profile was loaded.
        #[arg(long, default_value = "compare/before")]
        before: PathBuf,
        /// Folder recorded with `record` while the NEW profile was loaded.
        #[arg(long, default_value = "compare/after")]
        after: PathBuf,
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
            std::fs::write(&cli.config, DEFAULT_CONFIG_FILE)?;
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
            dir,
            model,
            tone,
            out,
        } => {
            let mut config = Config::load(&cli.config)?;
            if let Some(model) = model {
                config.model = model;
            }
            if let Some(tone) = tone {
                config.eq.tone = tone;
                config.eq.target_curve = None;
            }
            let out = out.unwrap_or_else(|| dir.join("suggestion.json"));
            analyse(&config, &dir, &out)?;
        }
        Command::Calibrate { out_dir } => {
            let config = Config::load(&cli.config)?;
            record(&config, &out_dir)?;
            analyse(&config, &out_dir, &out_dir.join("suggestion.json"))?;
            println!(
                "\nNext: save this as a new mic profile with\n  goxlr-autotune export-profile --base \"<your current profile>\" --name \"Autotune\""
            );
        }
        Command::ListProfiles { dir } => {
            let dir = profile_dir(dir)?;
            println!("Mic profiles in {}:", dir.display());
            for name in profile::list_profiles(&dir)? {
                println!("  {name}");
            }
        }
        Command::ExportProfile {
            base,
            name,
            settings,
            dir,
        } => {
            let dir = profile_dir(dir)?;
            let base = profile::resolve(&base, Some(&dir))?;
            let suggestion = load_suggestion(&settings)?;
            let out = profile::export(&base, &suggestion, &dir, &name)?;
            println!("Created the mic profile \"{name}\":\n  {}", out.display());
            println!("Based on: {}", base.display());
            println!(
                "\nTo use it: in the GoXLR app open the Mic page, load the profile \"{name}\" \
                 (restart the app if it isn't listed yet).\nTo undo: load your previous profile."
            );
        }
        Command::Compare { before, after } => {
            let config = Config::load(&cli.config)?;
            let b = compare::summarise(&before, &config)?;
            let a = compare::summarise(&after, &config)?;
            println!(
                "Before: {}\nAfter:  {}\n",
                before.display(),
                after.display()
            );
            println!("{}", compare::report(&b, &a, &config));
        }
        Command::Apply {
            settings,
            serial,
            yes,
        } => {
            let config = Config::load(&cli.config)?;
            let suggestion = load_suggestion(&settings)?;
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

fn profile_dir(dir: Option<PathBuf>) -> Result<PathBuf> {
    match dir {
        Some(dir) if dir.is_dir() => Ok(dir),
        Some(dir) => bail!("{} is not a folder", dir.display()),
        None => profile::default_mic_profile_dir().ok_or_else(|| {
            anyhow::anyhow!(
                "couldn't find Documents\\GoXLR\\MicProfiles; pass the folder with --dir"
            )
        }),
    }
}

fn load_suggestion(path: &Path) -> Result<suggest::Suggestion> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("could not read {}", path.display()))?;
    serde_json::from_str(&text)
        .with_context(|| format!("{} is not a valid suggestion file", path.display()))
}

/// Starts a thread that sets the returned flag when Enter is pressed.
fn enter_pressed() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    let setter = flag.clone();
    std::thread::spawn(move || {
        let mut line = String::new();
        // Ok(0) means there is no keyboard input (e.g. run from a script): never stop early.
        if matches!(std::io::stdin().read_line(&mut line), Ok(n) if n > 0) {
            setter.store(true, Ordering::Relaxed);
        }
    });
    flag
}

fn record(config: &Config, out_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(out_dir)?;
    let (device, name) = audio::find_device(config.device.as_deref())?;
    println!("Recording from: {name}");
    let steps = if config.typing_seconds > 0.0 { 3 } else { 2 };

    println!(
        "\nStep 1 of {steps}: stay quiet for {:.0} seconds so the background noise can be measured.",
        config.noise_seconds
    );
    countdown(3);
    let noise = audio::record(&device, 0.0, config.noise_seconds, None)?;
    audio::save_wav(&out_dir.join("noise.wav"), &noise)?;

    println!(
        "\nStep 2 of {steps}: read these lines aloud at your normal volume, at your own pace.\n\
         Press Enter when you've finished (after at least {:.0} s; it stops by itself after {:.0} s).\n",
        config.voice_min_seconds, config.voice_max_seconds
    );
    for line in READING_SCRIPT {
        println!("  {line}\n");
    }
    countdown(3);
    println!("Start reading now...");
    let stop = enter_pressed();
    let voice = audio::record(
        &device,
        config.voice_min_seconds,
        config.voice_max_seconds,
        Some(&stop),
    )?;
    audio::save_wav(&out_dir.join("voice.wav"), &voice)?;
    println!("Got {:.0} seconds of reading.", voice.seconds());

    if config.typing_seconds > 0.0 {
        println!(
            "\nStep 3 of {steps}: without speaking, type normally on your keyboard for {:.0} seconds\n\
             (into Notepad or anywhere; what you type is ignored).",
            config.typing_seconds
        );
        countdown(3);
        println!("Start typing now...");
        let typing = audio::record(&device, 0.0, config.typing_seconds, None)?;
        audio::save_wav(&out_dir.join("typing.wav"), &typing)?;
    }
    println!("Done. Saved recordings to {}", out_dir.display());
    Ok(())
}

fn analyse(config: &Config, dir: &Path, out: &Path) -> Result<()> {
    let noise_audio = audio::load_wav(&dir.join("noise.wav"))?;
    let voice_audio = audio::load_wav(&dir.join("voice.wav"))?;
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
    let typing_path = dir.join("typing.wav");
    let typing = if typing_path.exists() {
        Some(analysis::analyse_typing(
            &audio::load_wav(&typing_path)?,
            &noise,
        )?)
    } else {
        None
    };
    let suggestion = suggest::suggest(&noise, &voice, typing.as_ref(), config);

    println!("{}", suggestion.report(&noise, &voice, typing.as_ref()));
    if let Some(parent) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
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
