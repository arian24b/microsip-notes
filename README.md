# MicroSIP Notes

Record computer playback or import [MicroSIP](https://www.microsip.org/help) WAV files. Search Persian transcripts, click a timestamp to play the audio, and review contacts and daily notes. [tinyasr](https://github.com/dkaraush/tinyasr) and voice detection run on your computer. The app does not open your microphone.

**Notify participants before recording and get any required consent.** System capture can include other calls, media, private messages and alerts. Choose a single app when possible. Playback usually contains just the remote side of a call. To get both sides, enable MicroSIP recording and import its WAV.

## Desktop archive

1. Extract the entire package. On Windows run `microsip-notes.exe` with `WebView2Loader.dll` beside it. Install [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if missing. On Apple Silicon open **MicroSIP Notes.app**. These local builds have no publisher signature or Apple notarization. Build from source if your system blocks them.
2. Choose a unique passphrase of at least 12 characters. Store it safely. **There is no password reset.**
3. Choose **Import WAV** for a finished recording, or **New recording** to select a playback source and optional contact. See platform requirements below. On macOS, grant recording access to the app when prompted.
4. Use **Pause**, **Resume** or **Stop** in the window or tray. Green means idle, red means recording, amber means paused and blue means saving. Closing the window hides it. Click **Lock archive** to clear the session or choose **Quit** from the tray. Wait for saving to finish before quitting.

Commands without arguments open this desktop interface. Tray recording reuses the last selection in the current unlocked session. The first time, select a source in the window.

### Find and review

- **Library** searches Persian text, names and apps using SQLite FTS5. It normalizes Persian/Arabic letter and numeral variants. Select a match to jump to the matching passage. Click a timestamp or seek in the waveform. Pause capture before playing archive audio.
- **Labels** assigns contacts and corrects speaker names. **Contacts** groups recordings by contact and lets you save profile notes. **Daily digest** collects summaries and suggested actions by recording day. **Jalali** switches date display. The date filter uses the system date picker and a Gregorian date.
- **Summary** selects up to three passages locally. **Follow-ups** quotes possible actions and deadlines based on Persian cues. Check suggestions against the audio. These are extractive notes, and speech recognition may get names or numbers wrong.
- **Export** writes an unencrypted Markdown file with timestamps, notes and transcripts into a folder you choose, including an Obsidian vault. Export a clip, contact history or daily digest. A synced vault can share this text externally.

### Optional offline models

Install once per user with Python 3.12 and internet access. This downloads pinned Python packages and checksum-verified model files into `~/.microsip-notes/models` (on Windows, under your user profile). The core archive, keyword search, transcription and playback work without Python.

```powershell
py -3.12 install_models.py
```

```bash
python3.12 install_models.py
```

- **Speakers** estimates turns for one clip using [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), pyannote segmentation and 3D-Speaker. Each transcript line gets the speaker with the longest overlap. Labels are local to the clip, can miss interruptions and are editable. Running again replaces speaker labels.
- Select **Meaning**, type a question and press Enter. Local [multilingual MiniLM](https://huggingface.co/Xenova/paraphrase-multilingual-MiniLM-L12-v2) compares lines to the query, returns up to 30 clips and selects the best matching timestamp in each. Embeddings are recomputed for each search so large archives take longer.

### Optional OpenAI notes

Enter your own [OpenAI API key](https://platform.openai.com/api-keys) in **Settings** for this session, or enter it once in **OpenAI notes**. Confirm **Send transcript** for each clip. Only that transcript, including timestamps and speaker labels, goes to the [Responses API](https://developers.openai.com/api/docs/guides/structured-outputs) with `gpt-5-mini` and `store: false`. Audio stays on the device. Successful responses replace the selected summary and task list. No key is saved to disk by the app. Clear it in Settings, lock or quit to end the session. API charges and [OpenAI data controls](https://developers.openai.com/api/docs/guides/your-data) apply. Only send transcripts you are authorized to share.

### Storage and exclusions

The desktop archive uses Argon2id and XChaCha20-Poly1305 for audio, transcript metadata, profiles and settings. The full-text index lives in memory while unlocked. Clip counts, sizes and database structure remain visible. Quit before backing up `archive.sqlite` in the following location.

- Windows — `%LOCALAPPDATA%\com.arian24b.microsipnotes`
- macOS — `~/Library/Application Support/com.arian24b.microsipnotes`

Opus targets 24 kb/s, about 11 MB per hour plus metadata. A clip closes after about five minutes, ten seconds of digital silence, a stream gap, pause or stop. Unfinished audio is held in memory and can be lost on a crash. Imports use the WAV modification time as the approximate call end, accept up to an hour and split at five minutes. Original files remain unchanged.

**Settings** can stop capture after a clip exceeds a storage threshold. Imports may exceed it. Nothing is auto-deleted. With exclusions set, desktop capture only opens eligible apps already playing at start or resume. New apps need a restart of recording. Missing or unsupported app combinations may fail. Windows process trees may include helper processes. Test your setup before relying on filtering.

### Local REST API

Disabled by default. **Settings → Enable local API** displays a loopback URL and a random bearer token. Use both as shown. Access is read-only and expires on disable, lock or quit. Keep the token private. Any client with it can read decrypted content.

| Request | Result |
| --- | --- |
| `GET /v1/recordings` | All entries and transcript lines |
| `GET /v1/recordings/{id}` | One entry |
| `GET /v1/recordings/{id}/audio` | Ogg Opus bytes |

## Command-line capture on Windows or macOS

**These legacy commands write unencrypted WAV and text files outside the desktop archive. Desktop settings and exclusions do not apply.** Use the desktop for encrypted capture. For macOS command-line use, the executable is in `MicroSIP Notes.app/Contents/MacOS/`.

Extract the package, open a terminal in the executable's folder and choose one command. Minimize the terminal to keep recording. **Press Ctrl+C once and wait for the last note before closing.**

### Windows PowerShell

```powershell
# Record the mix playing through the default speakers or headphones
.\microsip-notes.exe --record "$HOME\AudioArchive"

# List running apps, then capture one with a contact label
.\microsip-notes.exe --apps
.\microsip-notes.exe --record "$HOME\AudioArchive" --app MicroSIP --person "سارا"
```

System playback requires Windows 10 build 19041 or newer. Single-app capture requires build 20348 or newer, including Windows 11. It includes the selected process and its children.

### macOS Terminal

```bash
./microsip-notes --record "$HOME/AudioArchive"
./microsip-notes --apps
./microsip-notes --record "$HOME/AudioArchive" --app "FaceTime" --person "سارا"
```

Use macOS 14.2+ for system audio. Allow the requested access in **System Settings → Privacy & Security → Screen & System Audio Recording** for the terminal or app launching the command. App capture may require ScreenCaptureKit permission. Only audio is saved. Some apps play audio through separate helpers that app capture may miss.

### Find a recording

- With no flags after the folder, all apps on the default output share one track. Audio routed to other devices or protected by the OS may be absent.
- `--app` selects one running application by name. Use `--apps` to check names. Missing or ambiguous matches fail without switching to system capture.
- `--person` labels the whole session with a contact you choose. It works with either mode. Stop and restart to change the label. It does not identify speakers.
- Playback generally contains only the remote side of a call. For both sides, use MicroSIP's built-in call recorder and the folder watcher below.

Example archive with a manually assigned contact and app filter

```text
AudioArchive/
  person-سارا/app-MicroSIP/2026-12-30/
    14-05-02.025+0330.wav
    14-05-02.025+0330.notes.txt
  system/2026-12-30/
    15-12-30.410+0330.wav
    15-12-30.410+0330.notes.txt
```

Names use local start time and UTC offset. Timestamps inside each note are relative to its WAV. Clips start on nonzero audio and close after about five minutes, ten seconds of digital silence, a stream gap or a stop. Transcription runs in parallel when each clip closes. Speech can split across clips. To retry a failed transcription, pass the saved WAV as the only argument.

**Storage** is about 115 MB per recorded hour (16 kHz, 16-bit mono). Audio, labels and transcripts are unencrypted. Use a private local folder outside Git and cloud sync. Files are kept until you delete them. Recording starts only with `--record`.

## Watch MicroSIP recordings on Windows

1. Tell everyone about recording and transcription before recording begins. Obtain any consent required for your calls.
2. In MicroSIP settings, choose a private local recording folder and WAV format. Enable automatic recording if your callers have already been notified. Otherwise use **REC** after notice and consent.
3. Drag the recording folder onto `microsip-notes.exe` and minimize the window. Alternatively, run this from PowerShell in the executable's folder, replacing the example path.

   ```powershell
   .\microsip-notes.exe "C:\Calls"
   ```

4. Finish a short test call. Open `call.notes.txt` next to `call.wav`. Check that you can hear both sides in the WAV. Press Ctrl+C in the watcher window to stop taking notes. Stop recording separately in MicroSIP.

To start minimized at sign-in, press **Win+R**, enter `shell:startup`, and create a shortcut there. Set its target to e.g. `"C:\Tools\microsip-notes.exe" "C:\Calls"` and **Run** to **Minimized**. Remove the shortcut to disable automatic startup.

### MicroSIP input and notes

- Every five seconds the watcher checks the selected folder, including existing WAVs. It skips subfolders and existing notes. On Windows it waits for MicroSIP to close each file.
- Input is 16-bit PCM WAV, mono or stereo, 8–48 kHz. Both channels are mixed. MP3 is ignored. Drop one WAV onto the executable to process only that file.
- Each UTF-8 note contains the transcript with elapsed minutes and seconds. Possible follow-ups and times appear first as quotes when Persian cues such as «قرار شد», «پیگیری» or «فردا» match. These are keyword matches. Verify names, numbers and commitments against the audio.
- Use unique recording filenames. Move a note away to regenerate it. Audio and plain-text notes stay on disk until you remove them. Keep them outside shared, cloud-synced and Git folders.

## Build from source

Use current stable Rust. On Windows use Git Bash and Visual Studio C++ Build Tools. On macOS use Terminal and Xcode Command Line Tools. Run from the repository root.

```bash
bash setup.sh
cargo test --locked
cargo build --release --locked
```

Setup fetches pinned tinyasr sources and only the required model files. Run `target/release/microsip-notes.exe` on Windows or `target/release/microsip-notes` on macOS. The core Persian model is embedded. Keep the Windows loader beside the executable when using a dynamically linked WebView2 build. See above for optional local models.

## Credits

[capture-system-or-process-audio](https://github.com/s0d3s/capture-system-or-process-audio) handles native playback capture.

[tinyasr and Persian model](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) and [Hound](https://github.com/ruuda/hound) (© 2015 Ruud van Asseldonk) use Apache 2.0. [Silero VAD](https://github.com/snakers4/silero-vad) uses MIT. See [third-party licenses](THIRD-PARTY.txt).
