# MicroSIP Notes

Turn completed [MicroSIP](https://www.microsip.org/help) recordings into Persian notes with [tinyasr](https://github.com/dkaraush/tinyasr). The Windows app runs locally with the Persian model and Silero voice detector built in. It never opens your microphone or sends audio or text over the network.

## Windows setup

1. Tell everyone about recording and transcription before recording begins. Obtain any consent required for your calls.
2. In MicroSIP settings, choose a private local recording folder and WAV format. Enable automatic recording if your callers have already been notified. Otherwise use **REC** after notice and consent.
3. Drag the recording folder onto `microsip-notes.exe` and minimize the window. Alternatively, run this from PowerShell in the executable's folder, replacing the example path.

   ```powershell
   .\microsip-notes.exe "C:\Calls"
   ```

4. Finish a short test call. Open `call.notes.txt` next to `call.wav`. Check that you can hear both sides in the WAV. Press Ctrl+C in the watcher window to stop taking notes. Stop recording separately in MicroSIP.

To start minimized at sign-in, press **Win+R**, enter `shell:startup`, and create a shortcut there. Set its target to e.g. `"C:\Tools\microsip-notes.exe" "C:\Calls"` and **Run** to **Minimized**. Remove the shortcut to disable automatic startup.

## What gets saved

- Every five seconds the watcher checks the selected folder, including existing WAVs. It skips subfolders and existing notes. On Windows it waits for MicroSIP to close each file.
- Input is 16-bit PCM WAV, mono or stereo, 8–48 kHz. Both channels are mixed. MP3 is ignored. Drop one WAV onto the executable to process only that file.
- Each UTF-8 note contains the transcript with elapsed minutes and seconds. Possible follow-ups and times appear first as quotes when Persian cues such as «قرار شد», «پیگیری» or «فردا» match. These are keyword matches. Verify names, numbers and commitments against the audio.
- Use unique recording filenames. Move a note away to regenerate it. Audio and plain-text notes stay on disk until you remove them. Keep them outside shared, cloud-synced and Git folders.

## Build from source

Use current stable Rust and Git Bash on Windows. Run from the repository root.

```bash
bash setup.sh
cargo test --locked
cargo build --release --locked
```

Setup fetches pinned tinyasr sources and only the required model files. Copy `target/release/microsip-notes.exe` to the Windows PC. No separate models or runtime downloads are needed.

## Credits

[tinyasr and Persian model](https://github.com/dkaraush/tinyasr/tree/c2e03f26442ab2e4b9e14c3919a85eede2f86d84) and [Hound](https://github.com/ruuda/hound) (© 2015 Ruud van Asseldonk) use Apache 2.0. [Silero VAD](https://github.com/snakers4/silero-vad) uses MIT. See [third-party licenses](THIRD-PARTY.txt).
