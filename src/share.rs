use crate::{
    Result,
    archive::{Entry, Vault},
};
use chacha20poly1305::aead::{OsRng, rand_core::RngCore};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use tiny_http::{Header, Method, Response, Server};

#[derive(Clone, Default)]
pub struct Library(pub Arc<Mutex<Option<Vault>>>);

impl Library {
    pub fn read<T>(&self, f: impl FnOnce(&Vault) -> Result<T>) -> Result<T> {
        let guard = self.0.lock().map_err(|_| "Archive unavailable")?;
        f(guard.as_ref().ok_or("Archive is locked")?)
    }
}

pub fn markdown(items: &[Entry]) -> String {
    let mut md = String::from("# MicroSIP Notes\n");
    for e in items {
        // Indent untrusted transcript content so Obsidian cannot load embedded media.
        md.push_str(&format!("\n## Recording {}\n\n", e.id));
        for (title, value) in [
            ("Session", format!("{} · {} · {}", e.date, e.person, e.app)),
            ("Summary", e.summary.clone()),
            ("Follow-ups", e.tasks.join("\n")),
            ("Transcript", e.transcript()),
        ] {
            if !value.is_empty() {
                md.push_str(&format!("### {title}\n\n"));
                for line in value.replace('\r', "").lines() {
                    md.push_str(&format!("    {line}\n"));
                }
                md.push('\n');
            }
        }
    }
    md
}

pub struct Api {
    pub url: String,
    pub token: String,
    alive: Arc<AtomicBool>,
}
impl Drop for Api {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
    }
}

impl Api {
    pub fn start(library: Library) -> Result<Self> {
        let server = Server::http("127.0.0.1:0").map_err(|e| e.to_string())?;
        let host = server.server_addr().to_string();
        let mut secret = [0u8; 32];
        OsRng.fill_bytes(&mut secret);
        let token: String = secret.iter().map(|b| format!("{b:02x}")).collect();
        let bearer = format!("Bearer {token}");
        let alive = Arc::new(AtomicBool::new(true));
        let running = alive.clone();
        let url = format!("http://{host}/v1/recordings");
        thread::spawn(move || {
            while running.load(Ordering::Acquire) {
                let request = match server.recv_timeout(Duration::from_millis(200)) {
                    Ok(Some(r)) => r,
                    Ok(None) => continue,
                    Err(_) => break,
                };
                if !running.load(Ordering::Acquire) {
                    break;
                }
                let authorized = request
                    .headers()
                    .iter()
                    .any(|h| h.field.equiv("Authorization") && h.value.as_str() == bearer);
                let local = request
                    .headers()
                    .iter()
                    .any(|h| h.field.equiv("Host") && h.value.as_str() == host);
                if !authorized || !local || request.method() != &Method::Get {
                    let _ = request.respond(Response::empty(403));
                    continue;
                }
                let result = library.read(|db| {
                    let path = request.url().trim_end_matches('/');
                    if path == "/v1/recordings" {
                        return Ok(("application/json", serde_json::to_vec(&db.list("")?)?));
                    }
                    let sub = path.strip_prefix("/v1/recordings/").ok_or("Not found")?;
                    if let Some(id) = sub.strip_suffix("/audio") {
                        return Ok(("audio/ogg", db.opus(id.parse()?)?));
                    }
                    Ok((
                        "application/json",
                        serde_json::to_vec(&db.get(sub.parse()?)?)?,
                    ))
                });
                match result {
                    Ok((mime, bytes)) => {
                        let response = Response::from_data(bytes)
                            .with_header(Header::from_bytes("Content-Type", mime).unwrap())
                            .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap());
                        let _ = request.respond(response);
                    }
                    Err(_) => {
                        let _ = request.respond(Response::empty(404));
                    }
                }
            }
        });
        Ok(Self { url, token, alive })
    }
}

#[test]
fn api_requires_bearer_and_markdown_quotes_transcripts() -> Result<()> {
    let vault = Vault::open(std::path::Path::new(":memory:"), "temporary secret")?;
    let item = Entry {
        summary: "![[untrusted]]".into(),
        ..Default::default()
    };
    assert!(markdown(std::slice::from_ref(&item)).contains("\n    ![[untrusted]]"));
    vault.add(item, b"audio")?;
    let api = Api::start(Library(Arc::new(Mutex::new(Some(vault)))))?;
    assert!(matches!(
        ureq::get(&api.url).call(),
        Err(ureq::Error::StatusCode(403))
    ));
    let rows: Vec<Entry> = ureq::get(&api.url)
        .header("Authorization", format!("Bearer {}", api.token))
        .call()?
        .body_mut()
        .read_json()?;
    assert_eq!(rows.len(), 1);
    Ok(())
}
