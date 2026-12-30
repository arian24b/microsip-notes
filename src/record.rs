use super::{Result, SAMPLE_RATE, USAGE, models, process};
use capture_system_or_process_audio::{
    self as audio, ByteOrder, CaptureManager, CaptureTarget, Channel, DefaultDeviceMode, Discovery,
    DiscoveryFilter, DitherMode, Format, Layout, OnRootExit, OutputConverterConfig, PartialReason,
    ProcessScope, SampleType, Stop,
};
use chrono::Local;
use hound::{WavSpec, WavWriter};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::BufWriter,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

pub fn apps() -> Result<()> {
    for name in app_names(false)? {
        println!("{name}");
    }
    Ok(())
}

fn options(mut args: impl Iterator<Item = OsString>) -> Result<(PathBuf, Option<String>)> {
    let mut folder = PathBuf::from(args.next().ok_or(USAGE)?);
    if folder.as_os_str().is_empty() || folder.as_os_str().to_string_lossy().starts_with("--") {
        return Err(USAGE.into());
    }
    let mut app = None;
    let mut person = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(USAGE)?.into_string().map_err(|_| USAGE)?;
        if value.trim().is_empty()
            || value.starts_with("--")
            || value.ends_with(['.', ' '])
            || value.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            || value.chars().any(char::is_control)
        {
            return Err("Use a nonempty app or contact name safe for a folder".into());
        }
        match flag.to_str() {
            Some("--app") if app.is_none() => app = Some(value),
            Some("--person") if person.is_none() => person = Some(value),
            _ => return Err(USAGE.into()),
        }
    }
    if let Some(name) = person {
        folder.push(format!("person-{name}"));
    }
    if let Some(name) = &app {
        folder.push(format!("app-{name}"));
    } else {
        folder.push("system");
    }
    Ok((folder, app))
}

pub fn run(args: impl Iterator<Item = OsString>) -> Result<()> {
    let (folder, app) = options(args)?;
    let models = models()?;
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    ctrlc::set_handler(move || signal.store(true, Ordering::Relaxed))?;
    println!(
        "Playback source: {}. Saving in {}",
        app.as_deref().unwrap_or("all apps on default output"),
        folder.display()
    );
    let mut manager = open(app.as_deref().unwrap_or(""), &[])?;
    record(&mut manager, &stop, &folder, models)
}

pub fn app_names(active: bool) -> Result<Vec<String>> {
    let list = audio::discover(DiscoveryFilter::applications(active, !active))?;
    let mut names: Vec<_> = list
        .targets
        .into_iter()
        .filter_map(|t| t.name().map(|n| n.to_string()))
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

pub fn open(app: &str, excluded: &[String]) -> Result<CaptureManager> {
    let scope = if cfg!(target_os = "macos") {
        ProcessScope::Exact
    } else {
        ProcessScope::Tree
    };
    let allowed = |name: &str| !excluded.iter().any(|e| e.eq_ignore_ascii_case(name));
    let targets = if app.is_empty() && excluded.is_empty() {
        vec![CaptureTarget::default_output(DefaultDeviceMode::Follow)]
    } else {
        // A mixed output cannot be redacted. Open only eligible applications.
        let names = if app.is_empty() {
            app_names(true)?
        } else {
            vec![app.to_owned()]
        };
        let mut targets = vec![];
        for name in names.into_iter().filter(|n| allowed(n)) {
            let target = Discovery::new()
                .find_app(&name, scope, OnRootExit::Stop)
                .map_err(|e| format!("{name}: {e}. Check the running application name."))?;
            if target.name().is_some_and(|n| allowed(n)) {
                targets.push(target);
            }
        }
        if targets.is_empty() {
            return Err("No eligible active apps. Start playback in an allowed app first.".into());
        }
        targets
    };
    let format = output_format();
    let request = audio::request(targets).with_output_converter(Some(OutputConverterConfig::new(
        format.clone(),
        DitherMode::None,
    )));
    let manager = CaptureManager::open(request)?;
    if manager.output_format().map(AsRef::as_ref) != Some(&format) {
        return Err("Capture backend did not provide 16 kHz mono PCM".into());
    }
    Ok(manager)
}

fn output_format() -> Format {
    Format::new(
        SampleType::I16,
        ByteOrder::Little,
        SAMPLE_RATE,
        1,
        Layout::Known(Arc::from([Channel::Mono])),
    )
    .expect("valid mono PCM format")
}

fn record(
    manager: &mut CaptureManager,
    stop: &AtomicBool,
    folder: &Path,
    models: tinyasr::Models,
) -> Result<()> {
    println!("Recording playback. Ctrl+C saves and stops.");
    let (send, receive) = mpsc::channel::<PathBuf>();
    // Keep draining device audio while tinyasr works on completed files.
    let worker = thread::spawn(move || {
        let mut failed = false;
        for path in receive {
            if let Err(error) = process(&path, &models) {
                eprintln!("Notes failed for {}: {error}", path.display());
                failed = true;
            }
        }
        failed
    });
    let mut clip = None;
    let result = capture(manager, stop, folder, &mut clip, &send);
    manager.stop(Stop::Abort);
    let saved = finish(clip, &send);
    drop(send);
    let failed = worker.join().map_err(|_| "Transcription worker stopped")?;
    saved?;
    result?;
    if failed {
        return Err("Some notes failed. Retry with the saved WAV files.".into());
    }
    Ok(())
}

struct Clip {
    path: PathBuf,
    writer: WavWriter<BufWriter<File>>,
    quiet: u32,
}

impl Clip {
    fn start(folder: &Path) -> Result<Self> {
        let now = Local::now();
        let day = folder.join(now.format("%Y-%m-%d").to_string());
        let mut dirs = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dirs.mode(0o700);
        }
        dirs.recursive(true).create(&day)?;
        let path = day.join(format!("{}.wav", now.format("%H-%M-%S%.3f%z")));
        let file = File::create_new(&path)?;
        let writer = WavWriter::new(
            BufWriter::new(file),
            WavSpec {
                channels: 1,
                sample_rate: SAMPLE_RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        println!("Recording {}", path.display());
        Ok(Self {
            path,
            writer,
            quiet: 0,
        })
    }

    fn write(&mut self, pcm: &[u8]) -> Result<bool> {
        let before = self.writer.len();
        for &pair in pcm.as_chunks::<2>().0 {
            let sample = i16::from_le_bytes(pair);
            self.writer.write_sample(sample)?;
            self.quiet = if sample == 0 { self.quiet + 1 } else { 0 };
        }
        let frames = self.writer.len();
        if frames / SAMPLE_RATE != before / SAMPLE_RATE {
            self.writer.flush()?;
        }
        Ok(frames >= 300 * SAMPLE_RATE || self.quiet >= 10 * SAMPLE_RATE)
    }
}

fn finish(clip: Option<Clip>, send: &mpsc::Sender<PathBuf>) -> Result<()> {
    if let Some(clip) = clip {
        clip.writer.finalize()?;
        send.send(clip.path)?;
    }
    Ok(())
}

fn capture(
    manager: &mut CaptureManager,
    stop: &AtomicBool,
    folder: &Path,
    clip: &mut Option<Clip>,
    send: &mpsc::Sender<PathBuf>,
) -> Result<()> {
    pump(
        manager,
        || stop.load(Ordering::Relaxed),
        |pcm, gap| {
            if clip.is_none() && pcm.iter().any(|&byte| byte != 0) {
                *clip = Some(Clip::start(folder)?);
            }
            if let Some(active) = clip
                && (active.write(pcm)? || gap)
            {
                finish(clip.take(), send)?;
            }
            Ok(())
        },
    )
}

pub fn pump(
    manager: &mut CaptureManager,
    stop: impl Fn() -> bool,
    mut push: impl FnMut(&[u8], bool) -> Result<()>,
) -> Result<()> {
    let mut bytes = [0; 3200];
    while !stop() {
        let block = manager
            .read_into(&mut bytes, 1600, Duration::from_millis(500))
            .map_err(|error| format!("Audio read failed: {error:?}"))?;
        let pcm = &bytes[..block.frames * 2];
        if !stop() {
            push(pcm, block.frames == 0 || block.control.is_some())?;
        }
        match block.reason {
            PartialReason::Failure(error) => {
                return Err(format!("Capture failed: {error:?}").into());
            }
            PartialReason::Eof | PartialReason::Cancelled => break,
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_stay_in_archive_and_bad_flags_never_select_system() {
        let parse = |args: &[&str]| options(args.iter().map(OsString::from));
        let (dir, app) = parse(&["root", "--person", "سارا", "--app", "Music"]).unwrap();
        assert_eq!(dir, Path::new("root/person-سارا/app-Music"));
        assert_eq!(app.as_deref(), Some("Music"));
        assert_eq!(parse(&["root"]).unwrap(), ("root/system".into(), None));
        assert!(parse(&["root", "--app", ""]).is_err());
        assert!(parse(&["root", "--person", "../other"]).is_err());
        assert!(parse(&["root", "--app", "A", "--app", "B"]).is_err());
        assert!(parse(&["--app", "Music"]).is_err());
    }

    #[test]
    fn archive_finalizes_playable_audio_after_silence() -> Result<()> {
        let root = std::env::temp_dir().join(format!("microsip-test-{}", std::process::id()));
        fs::create_dir(&root)?;
        let mut clip = Clip::start(&root)?;
        assert!(!clip.write(&[1, 0, 0, 128])?);
        assert!(clip.write(&vec![0; 320000])?);
        let (send, receive) = mpsc::channel();
        finish(Some(clip), &send)?;
        let path = receive.try_recv()?;
        let mut reader = hound::WavReader::open(&path)?;
        assert_eq!(reader.duration(), 160002);
        assert_eq!(reader.spec().sample_rate, 16000);
        assert_eq!(
            reader
                .samples::<i16>()
                .take(2)
                .collect::<hound::Result<Vec<_>>>()?,
            [1, -32768]
        );
        drop(reader);
        fs::remove_file(&path)?;
        fs::remove_dir(path.parent().unwrap())?;
        fs::remove_dir(root)?;
        Ok(())
    }
}
