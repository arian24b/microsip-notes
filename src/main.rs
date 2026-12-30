use std::{
    env, fs,
    io::{BufReader, Read, Write},
    path::Path,
    thread,
    time::Duration,
};
use tinyasr::{Models, SAMPLE_RATE, Transcription, Word};

mod archive;
mod record;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "Usage:
  microsip-notes <MicroSIP recordings folder | call.wav>
  microsip-notes --apps
  microsip-notes --record <archive folder> [--app NAME] [--person NAME]
Without --app, recording includes all playback on the default output. Ctrl+C saves and stops.";

fn models() -> Result<Models> {
    Ok(Models::load(tinyasr::Files {
        asr: include_bytes!("../tinyasr/models/fa.tzf"),
        vad: include_bytes!("../tinyasr/models/silero_vad.onnx"),
    })?)
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let input = args.next().ok_or(USAGE)?;
    if input == "--help" {
        println!("{USAGE}");
        return Ok(());
    }
    if input == "--apps" && args.len() == 0 {
        return record::apps();
    }
    if input == "--record" {
        return record::run(args);
    }
    let path = Path::new(&input);
    if args.next().is_some() || !(path.is_dir() || (path.is_file() && is_wav(path))) {
        return Err(USAGE.into());
    }
    let models = models()?;
    if path.is_file() {
        return process(path, &models);
    }

    println!(
        "Watching {} for completed WAV calls. Ctrl+C stops.",
        path.display()
    );
    loop {
        if let Err(error) = scan(path, &models) {
            eprintln!("Cannot scan recordings: {error}");
        }
        thread::sleep(Duration::from_secs(5));
    }
}

fn is_wav(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
}

fn scan(folder: &Path, models: &Models) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if is_wav(&path)
            && entry.file_type()?.is_file()
            && let Err(error) = process(&path, models)
        {
            #[cfg(windows)]
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.raw_os_error() == Some(32))
            {
                continue; // MicroSIP still has the recording open.
            }
            eprintln!("{}: {error}", path.display());
        }
    }
    Ok(())
}

fn process(path: &Path, models: &Models) -> Result<()> {
    let note = path.with_extension("notes.txt");
    if note.try_exists()? {
        return Ok(());
    }

    let mut options = fs::File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let file = options.open(path)?;
    let mut asr = Transcription::new(models, "fa", tinyasr::DEFAULT_BEAM)?;
    let mut notes = Notes::default();
    read_audio(BufReader::new(&file), |chunk| {
        asr.push(chunk);
        for words in asr.by_ref() {
            notes.add(words);
        }
    })?;
    asr.finish();
    for words in asr {
        notes.add(words);
    }

    let mut output = fs::File::create_new(&note)?;
    if let Err(error) = output
        .write_all(notes.render().as_bytes())
        .and_then(|_| output.sync_all())
    {
        drop(output);
        fs::remove_file(&note)?;
        return Err(error.into());
    }
    println!("Saved {}", note.display());
    Ok(())
}

fn read_audio(input: impl Read, mut push: impl FnMut(&[f32])) -> Result<()> {
    let mut wav = hound::WavReader::new(input)?;
    let spec = wav.spec();
    if spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
        || !matches!(spec.channels, 1 | 2)
        || !(8000..=48000).contains(&spec.sample_rate)
    {
        return Err("Expected 16-bit PCM WAV, mono or stereo, 8–48 kHz".into());
    }
    if wav.duration() == 0 {
        return Err("Empty or unfinished WAV".into());
    }

    // Average each 16 kHz time interval, splitting input frames at fractional boundaries.
    let mut chunk = Vec::with_capacity(SAMPLE_RATE as usize);
    let mut remaining = spec.sample_rate;
    let mut sum = 0.0;
    let mut samples = wav.samples::<i16>();
    while let Some(left) = samples.next() {
        let mut sample = f32::from(left?) / 32768.0;
        if spec.channels == 2 {
            let right = samples.next().ok_or("Missing stereo sample")??;
            sample = (sample + f32::from(right) / 32768.0) / 2.0;
        }
        let mut width = SAMPLE_RATE;
        while width > 0 {
            let part = width.min(remaining);
            sum += sample * part as f32;
            remaining -= part;
            width -= part;
            if remaining == 0 {
                chunk.push(sum / spec.sample_rate as f32);
                remaining = spec.sample_rate;
                sum = 0.0;
                if chunk.len() == SAMPLE_RATE as usize {
                    push(&chunk);
                    chunk.clear();
                }
            }
        }
    }
    push(&chunk);
    Ok(())
}

#[derive(Default)]
struct Notes {
    highlights: String,
    transcript: String,
}

impl Notes {
    fn add(&mut self, words: Vec<Word>) {
        let Some(first) = words.first() else { return };
        let seconds = first.start as u32;
        let mut line = format!("[{:02}:{:02}] ", seconds / 60, seconds % 60);
        for (index, word) in words.iter().enumerate() {
            if index > 0 && !word.join {
                line.push(' ');
            }
            line.push_str(&word.text);
        }
        line.push('\n');
        // Quote possible follow-ups verbatim so they can be checked against the call.
        if [
            "پیگیری",
            "قرار شد",
            "باید",
            "لطفاً",
            "لطفا",
            "فردا",
            "ساعت",
            "مهلت",
            "جلسه",
        ]
        .iter()
        .any(|cue| line.contains(cue))
        {
            self.highlights.push_str(&line);
        }
        self.transcript.push_str(&line);
    }

    fn render(self) -> String {
        if self.transcript.is_empty() {
            return "گفتاری تشخیص داده نشد.\n".into();
        }
        if self.highlights.is_empty() {
            return self.transcript;
        }
        format!(
            "زمان‌ها و پیگیری‌های احتمالی\n{}\nمتن تماس\n{}",
            self.highlights, self.transcript
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn converts_both_channels_and_rejects_truncation() -> Result<()> {
        for rate in [8000, 16000, 44100, 48000] {
            let mut wav = Cursor::new(Vec::new());
            let mut writer = hound::WavWriter::new(
                &mut wav,
                hound::WavSpec {
                    channels: 2,
                    sample_rate: rate,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                },
            )?;
            for _ in 0..rate {
                writer.write_sample(0i16)?;
                writer.write_sample(16384i16)?;
            }
            writer.finalize()?;
            let data = wav.into_inner();
            let mut audio = Vec::new();
            read_audio(&data[..], |chunk| audio.extend_from_slice(chunk))?;
            assert_eq!(audio, vec![0.25; 16000]);
            assert!(read_audio(&data[..data.len() - 1], |_| {}).is_err());
        }
        Ok(())
    }

    #[test]
    fn quotes_followups_and_keeps_context() {
        let word = |text: &str, start| Word {
            text: text.into(),
            start,
            end: start + 0.5,
            join: false,
        };
        let mut notes = Notes::default();
        notes.add(vec![word("سلام", 0.0)]);
        notes.add(vec![word("جلسه", 65.2), word("فردا", 66.0)]);
        let text = notes.render();
        assert_eq!(text.matches("[01:05] جلسه فردا").count(), 2);
        assert_eq!(text.matches("[00:00] سلام").count(), 1);
    }
}
