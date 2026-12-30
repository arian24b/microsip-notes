use crate::{Result, SAMPLE_RATE};
use argon2::Argon2;
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, AeadCore, KeyInit, OsRng, Payload, rand_core::RngCore},
};
use opus_pure::{Application, MAX_PACKET_SAMPLES, OggOpusReader, OpusEncoder, Trim};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Default, Serialize, Deserialize, Debug, Clone)]
pub struct Line {
    pub second: u32,
    pub text: String,
    pub speaker: String,
}

#[derive(Default, Serialize, Deserialize, Debug, Clone)]
pub struct Entry {
    pub id: i64,
    pub date: String,
    pub app: String,
    pub person: String,
    pub seconds: u32,
    pub lines: Vec<Line>,
    pub summary: String,
    pub tasks: Vec<String>,
}

impl Entry {
    pub fn transcript(&self) -> String {
        self.lines
            .iter()
            .map(|l| {
                format!(
                    "[{:02}:{:02}] {} {}\n",
                    l.second / 60,
                    l.second % 60,
                    l.speaker,
                    l.text
                )
            })
            .collect()
    }
}

impl Line {
    pub fn from_words(words: Vec<tinyasr::Word>) -> Option<Self> {
        let second = words.first()?.start as u32;
        let mut text = String::new();
        for word in words {
            if !word.join && !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        Some(Self {
            second,
            text,
            speaker: String::new(),
        })
    }
}

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub excluded: Vec<String>,
    pub profiles: std::collections::BTreeMap<String, String>,
    pub limit_mb: u32,
}

pub struct Vault {
    db: Connection,
    cipher: XChaCha20Poly1305,
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter_map(|c| {
            Some(match c {
                'ك' => 'ک',
                'ي' | 'ى' => 'ی',
                '۰'..='۹' => (b'0' + (c as u32 - '۰' as u32) as u8) as char,
                '٠'..='٩' => (b'0' + (c as u32 - '٠' as u32) as u8) as char,
                '\u{200c}' => ' ',
                '\u{0640}' | '\u{064b}'..='\u{065f}' => return None,
                c => c,
            })
        })
        .collect()
}

impl Vault {
    pub fn open(path: &Path, password: &str) -> Result<Self> {
        if password.chars().count() < 12 {
            return Err("Use at least 12 characters".into());
        }
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA temp_store=MEMORY;
            CREATE TABLE IF NOT EXISTS vault (id INTEGER PRIMARY KEY CHECK(id=1),salt BLOB,checkval BLOB);
            CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY,data BLOB);
            CREATE TABLE IF NOT EXISTS clips(id INTEGER PRIMARY KEY AUTOINCREMENT,info BLOB,audio BLOB);
            CREATE VIRTUAL TABLE temp.search USING fts5(body);")?;
        let header: Option<(Vec<u8>, Vec<u8>)> = db
            .query_row("SELECT salt,checkval FROM vault", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?;
        let mut salt = [0; 16];
        if let Some((bytes, _)) = &header {
            salt = bytes.as_slice().try_into()?;
        } else {
            OsRng.fill_bytes(&mut salt);
        }
        let mut key = [0; 32];
        Argon2::default().hash_password_into(password.as_bytes(), &salt, &mut key)?;
        let vault = Self {
            db,
            cipher: XChaCha20Poly1305::new((&key).into()),
        };
        if let Some((_, check)) = header {
            vault
                .decrypt("check", &check)
                .map_err(|_| "Incorrect passphrase or damaged archive")?;
        } else {
            vault.db.execute(
                "INSERT INTO vault VALUES(1,?,?)",
                params![salt, vault.encrypt("check", b"v1")?],
            )?;
        }
        let tx = vault.db.unchecked_transaction()?;
        for entry in vault.list("")? {
            vault.index(&entry)?;
        }
        tx.commit()?;
        Ok(vault)
    }

    fn encrypt(&self, label: &str, data: &[u8]) -> Result<Vec<u8>> {
        let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
        let mut out = nonce.to_vec();
        out.extend(self.cipher.encrypt(
            &nonce,
            Payload {
                msg: data,
                aad: label.as_bytes(),
            },
        )?);
        Ok(out)
    }

    fn decrypt(&self, label: &str, blob: &[u8]) -> Result<Vec<u8>> {
        let (nonce, msg) = blob.split_at_checked(24).ok_or("Truncated archive")?;
        Ok(self.cipher.decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg,
                aad: label.as_bytes(),
            },
        )?)
    }

    pub fn settings(&self) -> Result<Settings> {
        let data: Option<Vec<u8>> = self
            .db
            .query_row("SELECT data FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()?;
        match data {
            None => Ok(Settings::default()),
            Some(data) => Ok(serde_json::from_slice(&self.decrypt("settings", &data)?)?),
        }
    }

    pub fn configure(&self, s: &Settings) -> Result<()> {
        let data = self.encrypt("settings", &serde_json::to_vec(s)?)?;
        self.db
            .execute("INSERT OR REPLACE INTO settings VALUES(1,?)", [data])?;
        Ok(())
    }

    pub fn usage(&self) -> Result<(i64, i64)> {
        Ok(self.db.query_row(
            "SELECT count(*),coalesce(sum(length(audio)+length(info)),0) FROM clips",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    fn index(&self, entry: &Entry) -> Result<()> {
        let text = [
            entry.date.as_str(),
            &entry.person,
            &entry.app,
            &entry.summary,
            &entry.tasks.join(" "),
            &entry.transcript(),
        ]
        .join(" ");
        self.db.execute(
            "INSERT OR REPLACE INTO search(rowid,body) VALUES(?,?)",
            params![entry.id, normalize(&text)],
        )?;
        Ok(())
    }

    fn write(&self, entry: &Entry) -> Result<()> {
        let data = self.encrypt(&format!("info-{}", entry.id), &serde_json::to_vec(entry)?)?;
        if self.db.execute(
            "UPDATE clips SET info=? WHERE id=?",
            params![data, entry.id],
        )? != 1
        {
            return Err("Recording not found".into());
        }
        self.index(entry)
    }

    pub fn add(&self, mut entry: Entry, opus: &[u8]) -> Result<i64> {
        let tx = self.db.unchecked_transaction()?;
        tx.execute("INSERT INTO clips DEFAULT VALUES", [])?;
        entry.id = tx.last_insert_rowid();
        let data = self.encrypt(&format!("audio-{}", entry.id), opus)?;
        tx.execute(
            "UPDATE clips SET audio=? WHERE id=?",
            params![data, entry.id],
        )?;
        self.write(&entry)?;
        tx.commit()?;
        Ok(entry.id)
    }

    pub fn update(&self, entry: &Entry) -> Result<()> {
        let tx = self.db.unchecked_transaction()?;
        self.write(entry)?;
        tx.commit()?;
        Ok(())
    }

    pub fn get(&self, id: i64) -> Result<Entry> {
        let data: Vec<u8> =
            self.db
                .query_row("SELECT info FROM clips WHERE id=?", [id], |row| row.get(0))?;
        Ok(serde_json::from_slice(
            &self.decrypt(&format!("info-{id}"), &data)?,
        )?)
    }

    pub fn opus(&self, id: i64) -> Result<Vec<u8>> {
        let data: Vec<u8> =
            self.db
                .query_row("SELECT audio FROM clips WHERE id=?", [id], |row| row.get(0))?;
        self.decrypt(&format!("audio-{id}"), &data)
    }

    pub fn list(&self, query: &str) -> Result<Vec<Entry>> {
        let terms = normalize(query)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .take(32)
            .map(|s| format!("\"{s}\"*"))
            .collect::<Vec<_>>()
            .join(" ");
        let mut stmt = self.db.prepare(if terms.is_empty() {
            "SELECT id FROM clips WHERE ?='' ORDER BY id DESC"
        } else {
            "SELECT rowid FROM search WHERE search MATCH ? ORDER BY rank"
        })?;
        let mut rows = stmt.query([terms])?;
        let mut items = vec![];
        while let Some(row) = rows.next()? {
            items.push(self.get(row.get(0)?)?);
        }
        Ok(items)
    }
}

pub fn encode(pcm: &[f32]) -> Result<Vec<u8>> {
    let mut enc = OpusEncoder::new(SAMPLE_RATE as i32, 1, Application::Voip)?;
    enc.bitrate_bps = 24000;
    Ok(enc.encode_ogg(pcm, Vec::new())?)
}

pub fn decode(bytes: &[u8]) -> Result<Vec<f32>> {
    let mut input = OggOpusReader::new_strict(bytes)?;
    let rate = SAMPLE_RATE as i32;
    if input.head().channel_count != 1 {
        return Err("Expected mono archive audio".into());
    }
    let mut decoder = input.head().decoder(rate)?;
    let mut trim = Trim::new(input.head(), rate, 1)?;
    let mut pcm = vec![];
    let mut block = [0.; MAX_PACKET_SAMPLES];
    for packet in input.packets() {
        let packet = packet?;
        let n = decoder.decode(&packet.data, MAX_PACKET_SAMPLES, &mut block)?;
        pcm.extend_from_slice(trim.keep(&packet, &block[..n]));
    }
    Ok(pcm)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encrypted_search_edit_and_playback() -> Result<()> {
        let file = std::env::temp_dir().join(format!("archive-{}.db", std::process::id()));
        let pass = "test passphrase only";
        let vault = Vault::open(&file, pass)?;
        let opus = encode(&vec![0.05; 16127])?;
        assert!(opus.starts_with(b"OggS") && opus.len() < 16000);
        let id = vault.add(
            Entry {
                person: "علی".into(),
                summary: "کِتاب ۱۲۳".into(),
                ..Default::default()
            },
            &opus,
        )?;
        let mut item = vault.list("علي كتاب 123")?.pop().unwrap();
        item.person = "Sara".into();
        vault.update(&item)?;
        assert!(vault.list("علی")?.is_empty());
        drop(vault);
        assert!(!String::from_utf8_lossy(&std::fs::read(&file)?).contains("Sara"));
        assert!(Vault::open(&file, "different password").is_err());
        let vault = Vault::open(&file, pass)?;
        assert_eq!(vault.list("sara")?[0].id, id);
        assert_eq!(decode(&vault.opus(id)?)?.len(), 16127);
        drop(vault);
        std::fs::remove_file(file)?;
        Ok(())
    }
}
