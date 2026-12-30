use crate::{
    Result, SAMPLE_RATE,
    archive::{Entry, Line, Settings, encode},
    models, read_audio, record,
    share::Library,
};
use chrono::{DateTime, Local};
use std::{
    fs::File,
    io::BufReader,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

pub const IDLE: u8 = 0;
pub const RECORDING: u8 = 1;
pub const PAUSED: u8 = 2;
pub const STOPPING: u8 = 3;
const CLIP: usize = 300 * SAMPLE_RATE as usize;

fn archive(lib: &Library, models: &tinyasr::Models, mut entry: Entry, pcm: &[f32]) -> Result<i64> {
    let opus = encode(pcm)?;
    entry.seconds = pcm.len().div_ceil(SAMPLE_RATE as usize) as u32;
    let mut asr = tinyasr::Transcription::new(models, "fa", tinyasr::DEFAULT_BEAM)?;
    for chunk in pcm.chunks(SAMPLE_RATE as usize) {
        asr.push(chunk);
        entry
            .lines
            .extend(asr.by_ref().filter_map(Line::from_words));
    }
    asr.finish();
    entry.lines.extend(asr.filter_map(Line::from_words));
    entry.outline();
    lib.read(|db| db.add(entry, &opus))
}

pub fn import(lib: &Library, path: &Path, person: &str) -> Result<i64> {
    let file = File::open(path)?;
    let modified: DateTime<Local> = file.metadata()?.modified()?.into();
    let mut pcm = Vec::new();
    // Bound a single import to one hour, including files with misleading headers.
    let max = 3600 * SAMPLE_RATE as usize;
    read_audio(BufReader::new(file), |block| {
        if pcm.len() <= max {
            pcm.extend_from_slice(block)
        }
    })?;
    if pcm.len() > max {
        return Err("Split WAVs longer than one hour before importing".into());
    }
    let models = models()?;
    let mut id = 0;
    for (i, chunk) in pcm.chunks(CLIP).enumerate() {
        let start = modified
            - chrono::Duration::seconds(((pcm.len() - i * CLIP) / SAMPLE_RATE as usize) as i64);
        id = archive(
            lib,
            &models,
            Entry {
                app: "WAV".into(),
                person: person.into(),
                date: start.to_rfc3339(),
                ..Default::default()
            },
            chunk,
        )?;
    }
    Ok(id)
}

pub fn listen(
    lib: Library,
    mode: Arc<AtomicU8>,
    app: &str,
    person: &str,
    settings: Settings,
) -> Result<()> {
    let models = models()?;
    let source = if app.is_empty() {
        if settings.excluded.is_empty() {
            "System"
        } else {
            "Filtered apps"
        }
    } else {
        app
    };
    let (tx, rx) = mpsc::sync_channel::<(Entry, Vec<f32>)>(2);
    let status = mode.clone();
    let worker = thread::spawn(move || -> std::result::Result<(), String> {
        for (entry, pcm) in rx {
            if let Err(e) = archive(&lib, &models, entry, &pcm) {
                status.store(STOPPING, Ordering::Release);
                return Err(e.to_string());
            }
            if settings.limit_mb > 0
                && lib.read(|db| db.usage()).map_err(|e| e.to_string())?.1
                    >= i64::from(settings.limit_mb) * 1_000_000
            {
                status.store(STOPPING, Ordering::Release);
            }
        }
        Ok(())
    });
    let listen = || -> Result<()> {
        while mode.load(Ordering::Acquire) != STOPPING {
            if mode.load(Ordering::Acquire) == PAUSED {
                thread::sleep(Duration::from_millis(100));
                continue;
            }
            let mut manager = record::open(app, &settings.excluded)?;
            let mut pcm = Vec::new();
            let mut date = String::new();
            let mut quiet = 0;
            let send = |data: &mut Vec<f32>, date: &str| -> Result<()> {
                if !data.is_empty() {
                    let entry = Entry {
                        date: date.into(),
                        app: source.into(),
                        person: person.into(),
                        ..Default::default()
                    };
                    tx.send((entry, std::mem::take(data)))
                        .map_err(|_| "Transcription worker stopped")?;
                }
                Ok(())
            };
            let result = record::pump(
                &mut manager,
                || mode.load(Ordering::Acquire) != RECORDING,
                |block, gap| {
                    if pcm.is_empty() {
                        if block.iter().all(|b| *b == 0) {
                            return Ok(());
                        }
                        date = Local::now().to_rfc3339();
                    }
                    for &pair in block.as_chunks::<2>().0 {
                        let sample = i16::from_le_bytes(pair);
                        quiet = if sample == 0 { quiet + 1 } else { 0 };
                        pcm.push(sample as f32 / 32768.);
                    }
                    if gap || pcm.len() >= CLIP || quiet >= 10 * SAMPLE_RATE {
                        send(&mut pcm, &date)?;
                    }
                    Ok(())
                },
            );
            manager.stop(capture_system_or_process_audio::Stop::Abort);
            send(&mut pcm, &date)?;
            result?;
            if mode.load(Ordering::Acquire) != PAUSED {
                break;
            }
        }
        Ok(())
    };
    let result = listen();
    mode.store(STOPPING, Ordering::Release);
    drop(tx);
    worker.join().map_err(|_| "Transcription failed")??;
    result
}

#[test]
fn import_audio_and_reopen_notes() -> Result<()> {
    use crate::archive::Vault;
    let lib = Library::default();
    let db = Vault::open(Path::new(":memory:"), "import-test-secret")?;
    *lib.0.lock().unwrap() = Some(db);
    let path = std::env::temp_dir().join(format!("microsip-import-{}.wav", std::process::id()));
    let file = File::create_new(&path)?;
    let mut wav = hound::WavWriter::new(
        file,
        hound::WavSpec {
            channels: 1,
            sample_rate: 8000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for _ in 0..8000 {
        wav.write_sample(0i16)?;
    }
    wav.finalize()?;
    let id = import(&lib, &path, "علی")?;
    std::fs::remove_file(path)?;
    lib.read(|db| {
        assert_eq!(db.get(id)?.seconds, 1);
        assert_eq!(db.list("علي")?.len(), 1);
        assert_eq!(crate::archive::decode(&db.opus(id)?)?.len(), 16000);
        Ok(())
    })
}
