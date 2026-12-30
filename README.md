# MicroSIP Notes

Record computer playback or transcribe completed [MicroSIP](https://www.microsip.org/help) recordings. [tinyasr](https://github.com/dkaraush/tinyasr) writes timestamped Persian notes locally. The Persian model and Silero voice detector are built in. Neither mode opens the microphone or uploads audio or text.

## Record playback on Windows or macOS

**Before recording, notify everyone involved and obtain any required consent.** System mode includes unrelated calls, alerts and private messages played aloud. A MicroSIP recording notice may not cover other apps. Choose one app to limit capture.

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

Setup fetches pinned tinyasr sources and only the required model files. Run `target/release/microsip-notes.exe` on Windows or `target/release/microsip-notes` on macOS. No separate models or runtime downloads are needed.

## Credits

[capture-system-or-process-audio](https://github.com/s0d3s/capture-system-or-process-audio) handles native playback capture.

[tinyasr and Persian model](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) and [Hound](https://github.com/ruuda/hound) (© 2015 Ruud van Asseldonk) use Apache 2.0. [Silero VAD](https://github.com/snakers4/silero-vad) uses MIT. See [third-party licenses](THIRD-PARTY.txt).
