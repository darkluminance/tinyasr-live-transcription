# Soundline

Live English captions on Windows using TinyASR. Click the mic, speak, and watch the captions update. Completed phrases fade after a pause. **Copy all** keeps the entire session available until you clear it or close the app.

**[Download Soundline for Windows x64](https://github.com/darkluminance/tinyasr-live-transcription/releases/latest/download/Soundline-Windows-x64.exe)** · [Release notes and checksums](https://github.com/darkluminance/tinyasr-live-transcription/releases/latest) · [Run the web version](#run-the-web-version) · [Build from source](#build-from-source)

![Soundline desktop app with its microphone and waveform](docs/windows.png)

## Run the Windows app

1. Download **Soundline-Windows-x64.exe** using the link above and open it. No installer, Python, Rust, API key or separate model download is needed.
2. Click the microphone or press **Space**. On first use, choose **Allow and start** to record or **Not now** to cancel. Soundline asks inside the app. Windows desktop microphone access must also be enabled.
3. Speak into the selected input. To change it, stop recording and click **Windows default microphone** (or the selected microphone name) below the timer.
4. Click the stop square or press **Space** again. Choose **Copy all** or press **Ctrl+C** to copy the transcript. **Clear** resets the text and timer.

Click the gear beside **On-device** to boost up to 64 words or phrases. Enter one per line, then choose **Save**. Changes apply to the next audio request, even during recording. Save an empty list to disable boosting. The Windows app keeps its own list in `%LOCALAPPDATA%\Soundline\hotwords.txt`, separate from the browser.

Soundline remembers your consent and selected input in `%LOCALAPPDATA%\Soundline\microphone.txt`. Choose **Revoke access** in the microphone menu to reset them. On Windows 11 the title bar uses a neutral color. Older versions may use the system title bar.

Use a recent Windows 10 or 11 x64 installation with an AVX2, FMA, F16C and BMI2 capable CPU and Direct3D 11 graphics for GPUI. Recognition runs on the CPU. The executable is unsigned. Verify the download against the release's `SHA256SUMS.txt` with PowerShell if Windows flags an unfamiliar publisher.

```powershell
Get-FileHash .\Soundline-Windows-x64.exe -Algorithm SHA256
```

## Run the web version

On the same Windows CPU target, install [Python 3.11 or newer](https://www.python.org/downloads/windows/) and use Chrome or Edge. The repository includes the Windows engine and model. No pip packages, Node.js, Git LFS or compiler are required.

[Download the source ZIP](https://github.com/darkluminance/tinyasr-live-transcription/archive/refs/heads/main.zip), extract it, and double-click **Start-Soundline.cmd**. Or run these commands from PowerShell.

```powershell
git clone https://github.com/darkluminance/tinyasr-live-transcription.git
cd tinyasr-live-transcription
python live.py --open
```

Allow microphone access at [127.0.0.1:8765](http://127.0.0.1:8765/). Keep the terminal open while using the page. Press **Ctrl+C** in the terminal to shut down the server. Copy the transcript before refreshing.

Open the gear in the top right to boost names and specialized terms. Enter one per line and save. The next audio request uses the list, even during recording. Save an empty list to turn boosting off. This can improve recognition of similar sounds, but may slow captions or favor the wrong word.

The list stays in this browser profile and is sent only to the local server. The server removes its temporary vocabulary file alongside the WAV after processing.

![Soundline web app showing a live caption from a speech sample](docs/web.png)

## How it works

Both apps use the local audio.cpp engine with 16 kHz mono audio and select English. Drafts can change as TinyASR gets more context. The model processes growing clips, so the time to first words depends on the speech and CPU.

- **Windows** uses GPUI and CPAL. A private worker loads TinyASR once per recording and receives audio through pipes in memory.
- **Web** uses an AudioWorklet and a Python loopback server. It runs the CLI for each request.
- **Both versions** request a first draft after about 600 ms of buffered speech and update roughly every 320 ms when processing keeps up. A phrase ends after 420 ms of silence, or 160 ms once the phrase reaches five seconds. The maximum window is eight seconds.
- Only the current sentence appears. Completed captions hold for 1.8 seconds and fade over 550 ms. **Copy all** retains the full session.
- No cloud service is used. The desktop app unpacks and verifies the engine, model and notices under `%LOCALAPPDATA%\Soundline\runtime` when you first start recording. You can remove that directory after closing the app.
- Only the browser version writes temporary WAV files. It removes them after processing under normal operation. Transcripts stay in memory until cleared or closed. Copying places text on the system clipboard.

## Build from source

Install [stable Rust for Windows MSVC](https://rustup.rs/) and [Visual Studio 2022 Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++** and the Windows SDK. Use an x64 Windows machine. Run the following from the repository root so Cargo reads `.cargo/config.toml`.

```powershell
cargo build --release --locked --manifest-path native/Cargo.toml
.\native\target\release\soundline.exe
```

The Rust build embeds `runtime/soundline-worker.exe`, the GGUF model and the license bundle. Only the resulting EXE is needed on the destination machine. If GPUI cannot find the shader compiler, set `GPUI_FXC_PATH` to the full path of the Windows SDK's x64 `fxc.exe` before building.

### Optional engine rebuild

The web CLI and native worker are included prebuilt. To replace both, install Git and CMake 3.20 or newer, then run the following in a fresh checkout. This builds the CPU-only TinyASR configuration with embedded model specifications and a static C++ runtime.

```powershell
git clone https://github.com/0xShug0/audio.cpp.git audio.cpp
git -C audio.cpp checkout 1a5ef27a9ebd4931c2317804be7e891934657364
# Applies scripts/tinyasr-hotwords.patch to the local audio.cpp checkout.
.\scripts\build-engine.ps1
.\scripts\build-worker.ps1
cargo build --release --locked --manifest-path native/Cargo.toml
```

See [third-party sources](THIRD_PARTY.md) for the model, conversion instructions and licenses. To refresh the notice bundle after changing dependencies, build the Windows app with the audio.cpp checkout present, run `python notices/generate.py`, then rebuild the app.

### Tests

```powershell
python -m unittest test_live
cargo test --release --locked --manifest-path native/Cargo.toml
```

With the optional audio.cpp checkout, run the end-to-end tests using the recording shown in the screenshot.

```powershell
$env:SOUNDLINE_TEST_WAV = (Resolve-Path "audio.cpp/assets/asr_validation/librispeech/librispeech_test_clean_6930-75918-0000.wav").Path
python -m unittest test_live
cargo test --release --locked --manifest-path native/Cargo.toml -- --ignored --nocapture
Remove-Item Env:SOUNDLINE_TEST_WAV
```

The native app reads that file instead of the microphone while the variable is set. The expected sentence is “Concord returned to its place amidst the tents.”

## Troubleshooting

- **No signal** — Choose the physical microphone from the menu under the timer. A virtual mixer or unused interface channel can be silent. Check mute and Windows input volume.
- **No speech detected** — Try a full English sentence. Short sounds may be too brief to transcribe.
- **No audio** — Check the default input device and the Windows microphone privacy settings for desktop apps. For the web version, also check site permissions.
- **Page won't open** — Run `python live.py` in a terminal and check the message. Use the exact loopback URL above. Opening the HTML file directly won't start the server.
- **Missing model or engine** — Extract the complete source ZIP or clone the repository again. The desktop release is the single-file option.

## Licensing

Soundline's original code is [MIT licensed](LICENSE). The bundled TinyASR weights, Silero VAD, audio.cpp and Rust dependencies have separate terms. See [THIRD_PARTY.md](THIRD_PARTY.md) for corresponding sources and [the distribution notices](notices/bundle.txt) for license texts.
