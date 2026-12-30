use crate::{
    Result, analysis,
    archive::{Settings, Vault, decode},
    live::{self, IDLE, PAUSED, RECORDING, STOPPING},
    record,
    share::{Api, Library, markdown},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Cursor, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, Ordering::SeqCst},
    },
    thread,
};
use tauri::{AppHandle, Manager, menu::MenuBuilder, tray::TrayIconBuilder};

#[derive(Default)]
struct Desktop {
    library: Library,
    mode: Arc<AtomicU8>,
    api: Mutex<Option<Api>>,
    error: Mutex<Option<String>>,
    operation: Mutex<()>,
    last: Mutex<Option<(String, String)>>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Action {
    Unlock {
        password: String,
    },
    Lock,
    Apps,
    Search {
        query: String,
    },
    Semantic {
        query: String,
    },
    Settings,
    Configure {
        settings: Settings,
    },
    Record {
        app: String,
        person: String,
    },
    Import {
        person: String,
    },
    Label {
        id: i64,
        person: String,
        speakers: Vec<String>,
    },
    Speakers {
        id: i64,
    },
    Openai {
        id: i64,
        key: String,
    },
    Export {
        ids: Vec<i64>,
    },
    Api {
        enabled: bool,
    },
}

fn indicator(app: &AppHandle, mode: u8) {
    if let Some(tray) = app.tray_by_id("recorder") {
        let (color, label) = match mode {
            RECORDING => ([228, 61, 55, 255], "Recording"),
            PAUSED => ([241, 171, 41, 255], "Paused"),
            STOPPING => ([96, 146, 209, 255], "Saving"),
            _ => ([41, 158, 121, 255], "Idle"),
        };
        let mut pixels = vec![0; 32 * 32 * 4];
        for y in 0i32..32 {
            for x in 0i32..32 {
                if (x - 16).pow(2) + (y - 16).pow(2) < 196 {
                    let pos = (32 * y + x) as usize * 4;
                    pixels[pos..pos + 4].copy_from_slice(&color);
                }
            }
        }
        let _ = tray.set_icon(Some(tauri::image::Image::new_owned(pixels, 32, 32)));
        let _ = tray.set_tooltip(Some(format!("MicroSIP Notes · {label}")));
    }
}

fn change(app: &AppHandle, cmd: &str) {
    let state = app.state::<Desktop>();
    let mode = state.mode.load(SeqCst);
    let next = match (cmd, mode) {
        ("pause", RECORDING) => PAUSED,
        ("pause", PAUSED) => RECORDING,
        ("stop", RECORDING | PAUSED) => STOPPING,
        _ => return,
    };
    if state
        .mode
        .compare_exchange(mode, next, SeqCst, SeqCst)
        .is_ok()
    {
        indicator(app, next);
    }
}

fn start(app: AppHandle, source: String, person: String) -> Result<()> {
    let state = app.state::<Desktop>();
    let settings = state.library.read(|db| {
        let config = db.settings()?;
        if config.limit_mb > 0 && db.usage()?.1 >= i64::from(config.limit_mb) * 1_000_000 {
            return Err("Archive limit reached. Increase the recording limit in Settings.".into());
        }
        Ok(config)
    })?;
    state
        .mode
        .compare_exchange(IDLE, RECORDING, SeqCst, SeqCst)
        .map_err(|_| "Already recording")?;
    *state.last.lock().unwrap() = Some((source.clone(), person.clone()));
    indicator(&app, RECORDING);
    thread::spawn(move || {
        let state = app.state::<Desktop>();
        let result = live::listen(
            state.library.clone(),
            state.mode.clone(),
            &source,
            &person,
            settings,
        );
        if let Err(e) = result {
            *state.error.lock().unwrap() = Some(e.to_string());
            show(&app);
        }
        state.mode.store(IDLE, SeqCst);
        indicator(&app, IDLE);
    });
    Ok(())
}

fn execute(app: &AppHandle, action: Action) -> Result<Value> {
    use Action::*;
    let state = app.state::<Desktop>();
    let _guard = state.operation.lock().map_err(|_| "Operation failed")?;
    let lib = &state.library;
    match action {
        Unlock { password } => {
            let folder = app.path().app_local_data_dir()?;
            fs::create_dir_all(&folder)?;
            let mut slot = lib.0.lock().unwrap();
            if slot.is_some() {
                return Err("Already unlocked".into());
            }
            *slot = Some(Vault::open(&folder.join("archive.sqlite"), &password)?);
        }
        Lock => {
            if state.mode.load(SeqCst) != IDLE {
                return Err("Stop recording before locking".into());
            }
            state.api.lock().unwrap().take();
            state.last.lock().unwrap().take();
            lib.0.lock().unwrap().take();
        }
        Apps => return Ok(json!(record::app_names(false)?)),
        Search { query } => return Ok(json!(lib.read(|db| db.list(&query))?)),
        Semantic { query } => {
            return Ok(json!(analysis::semantic(
                &query,
                &lib.read(|db| db.list(""))?
            )?));
        }
        Settings => return Ok(json!(lib.read(Vault::settings)?)),
        Configure { settings } => {
            if state.mode.load(SeqCst) != IDLE {
                return Err("Stop capture before changing settings".into());
            }
            lib.read(|db| db.configure(&settings))?;
        }
        Record {
            app: source,
            person,
        } => start(app.clone(), source, person)?,
        Import { person } => {
            lib.read(|_| Ok(()))?;
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("PCM WAV", &["wav"])
                .pick_file()
            {
                return Ok(json!(live::import(lib, &path, &person)?));
            }
        }
        Label {
            id,
            person,
            speakers,
        } => {
            lib.read(|db| {
                let mut entry = db.get(id)?;
                entry.person = person;
                if speakers.len() != entry.lines.len() {
                    return Err("Transcript changed. Reload first.".into());
                }
                for (line, name) in entry.lines.iter_mut().zip(speakers) {
                    line.speaker = name;
                }
                db.update(&entry)
            })?;
        }
        Speakers { id } => {
            let mut entry = lib.read(|db| db.get(id))?;
            analysis::diarize(&mut entry.lines, &decode(&lib.read(|db| db.opus(id))?)?)?;
            lib.read(|db| db.update(&entry))?;
        }
        Openai { id, key } => {
            let mut entry = lib.read(|db| db.get(id))?;
            let result = analysis::openai(&key, &entry.transcript())?;
            entry.summary = result.summary;
            entry.tasks = result.tasks;
            lib.read(|db| db.update(&entry))?;
        }
        Export { ids } => {
            let entries = lib.read(|db| {
                ids.into_iter()
                    .map(|id| db.get(id))
                    .collect::<Result<Vec<_>>>()
            })?;
            if let Some(folder) = rfd::FileDialog::new()
                .set_title("Choose an Obsidian vault or export folder")
                .pick_folder()
            {
                let name = chrono::Local::now()
                    .format("Notes-%Y%m%d-%H%M%S.md")
                    .to_string();
                let mut file = fs::File::create_new(folder.join(name))?;
                file.write_all(markdown(&entries).as_bytes())?;
                file.sync_all()?;
                return Ok(json!(true));
            }
        }
        Api { enabled } => {
            lib.read(|_| Ok(()))?;
            let mut server = state.api.lock().unwrap();
            if !enabled {
                server.take();
            } else {
                if server.is_none() {
                    *server = Some(crate::share::Api::start(lib.clone())?)
                }
                let api = server.as_ref().unwrap();
                return Ok(json!({"url":api.url,"token":api.token}));
            }
        }
    }
    Ok(Value::Null)
}

#[tauri::command]
async fn action(app: AppHandle, request: Action) -> std::result::Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || execute(&app, request).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn audio(app: AppHandle, id: i64) -> std::result::Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let result = (|| -> Result<_> {
            let bytes = app.state::<Desktop>().library.read(|db| db.opus(id))?;
            let mut wav = Cursor::new(Vec::new());
            let mut writer = hound::WavWriter::new(
                &mut wav,
                hound::WavSpec {
                    channels: 1,
                    sample_rate: 16000,
                    bits_per_sample: 16,
                    sample_format: hound::SampleFormat::Int,
                },
            )?;
            for sample in decode(&bytes)? {
                writer.write_sample((sample * 32768.) as i16)?;
            }
            writer.finalize()?;
            Ok(tauri::ipc::Response::new(wav.into_inner()))
        })();
        result.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn status(app: AppHandle) -> Value {
    let state = app.state::<Desktop>();
    let usage = state.library.read(Vault::usage).ok();
    let exists = app
        .path()
        .app_local_data_dir()
        .is_ok_and(|p| p.join("archive.sqlite").is_file());
    json!({"mode":state.mode.load(SeqCst),"usage":usage,"exists":exists,"error":state.error.lock().unwrap().take()})
}

#[tauri::command]
fn control(app: AppHandle, cmd: String) {
    change(&app, &cmd)
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn run() -> Result<()> {
    let app = tauri::Builder::default()
        .manage(Desktop::default())
        .invoke_handler(tauri::generate_handler![action, audio, status, control])
        .setup(|app| {
            let menu = MenuBuilder::new(app)
                .text("open", "Open archive")
                .text("record", "Record last source")
                .text("pause", "Pause / Resume")
                .text("stop", "Stop and save")
                .separator()
                .text("quit", "Quit")
                .build()?;
            TrayIconBuilder::with_id("recorder")
                .menu(&menu)
                .icon(app.default_window_icon().unwrap().clone())
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "quit" => app.exit(0),
                    "record" => {
                        let state = app.state::<Desktop>();
                        let last = state.last.lock().unwrap().clone();
                        if let Some((source, person)) = last {
                            if let Ok(_guard) = state.operation.try_lock() {
                                if let Err(e) = start(app.clone(), source, person) {
                                    *state.error.lock().unwrap() = Some(e.to_string());
                                    show(app)
                                }
                            } else {
                                show(app)
                            }
                        } else {
                            show(app)
                        }
                    }
                    "pause" | "stop" => change(app, event.id().as_ref()),
                    _ => show(app),
                })
                .build(app)?;
            indicator(app.handle(), IDLE);
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .build(tauri::generate_context!())?;
    app.run(|app, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event {
            let state = app.state::<Desktop>();
            if state.mode.load(SeqCst) != IDLE || state.operation.try_lock().is_err() {
                api.prevent_exit();
                change(app, "stop");
                show(app);
                *state.error.lock().unwrap() = Some("Finishing work. Quit again when idle.".into());
            }
        }
    });
    Ok(())
}
