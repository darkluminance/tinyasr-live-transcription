//! One microphone session. The audio callback never waits for the recognizer.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

const RATE: usize = 16_000;
const PAUSE: usize = RATE / 2; // 500 ms of silence
const MAX_PHRASE: usize = RATE * 12;
const WORKER: &str = "soundline-worker.exe";
const MODEL: &str = "tinyasr-en-ru-uk-q4_0.gguf";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub enum Event {
    Ready,
    Level(f32),
    Caption(String, bool),
    Error(String),
    Stopped,
}

pub struct Session {
    pub events: Receiver<Event>,
    stop: Arc<AtomicBool>,
}

impl Session {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn input_devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .into_iter()
        .flatten()
        .filter_map(|device| device.name().ok())
        .collect()
}

pub fn start(device: Option<String>) -> Session {
    let (tx, events) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let session = Session {
        events,
        stop: stop.clone(),
    };
    thread::spawn(move || {
        if let Err(err) = run(&tx, &stop, device.as_deref()) {
            let _ = tx.send(Event::Error(err.to_string()));
        }
        let _ = tx.send(Event::Stopped);
    });
    session
}

// Use a separate directory per bundle. Verify cached contents and install
// atomically so an interrupted first launch cannot leave a partial executable.
fn runtime() -> Result<PathBuf> {
    let files: [(&str, &[u8]); 3] = [
        (WORKER, include_bytes!("../../runtime/soundline-worker.exe")),
        (
            MODEL,
            include_bytes!("../../runtime/tinyasr-en-ru-uk-q4_0.gguf"),
        ),
        (
            "THIRD_PARTY.txt",
            include_bytes!("../../notices/bundle.txt"),
        ),
    ];
    let hashes = files.map(|(_, data)| Sha256::digest(data));
    let mut key = Sha256::new();
    for hash in &hashes {
        key.update(hash);
    }
    let version = key.finalize();
    let root = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?)
        .join("Soundline")
        .join("runtime")
        .join(format!("{version:x}"));
    fs::create_dir_all(&root)?;
    // Serialize extraction across concurrent launches. Windows may deny
    // replacement once another process has started the embedded executable.
    let install = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("install.lock"))?;
    install.lock()?;
    for ((name, data), expected) in files.into_iter().zip(hashes) {
        let path = root.join(name);
        if let Ok(mut file) = fs::File::open(&path) {
            let mut actual = Sha256::new();
            io::copy(&mut file, &mut actual)?;
            if actual.finalize() == expected {
                continue;
            }
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&root)?;
        tmp.write_all(data)?;
        tmp.persist(path)?;
    }
    Ok(root)
}

// One process owns one loaded model for the recording. Use a separate
// pipe thread so the capture loop can time out even on a stalled write.
struct Recognizer {
    child: Child,
    requests: Sender<Vec<u8>>,
    replies: Receiver<io::Result<String>>,
}

impl Recognizer {
    fn new(root: &Path) -> Result<Self> {
        let mut child = Command::new(root.join(WORKER))
            .current_dir(root)
            .arg(MODEL)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (requests, rx) = mpsc::channel::<Vec<u8>>();
        let (tx, replies) = mpsc::channel();
        thread::spawn(move || {
            for packet in rx {
                let reply = (|| {
                    input.write_all(&packet)?;
                    let mut header = [0; 4];
                    output.read_exact(&mut header)?;
                    let size = u32::from_le_bytes(header) as usize;
                    if size > 65536 {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "Invalid TinyASR reply",
                        ));
                    }
                    let mut bytes = vec![0; size];
                    output.read_exact(&mut bytes)?;
                    String::from_utf8(bytes)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
                })();
                if tx.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            requests,
            replies,
        })
    }

    fn transcribe(&self, pcm: &[i16]) -> Result<String> {
        let bytes = (pcm.len() * 2) as u32;
        let mut packet = Vec::with_capacity(4 + bytes as usize);
        packet.extend_from_slice(&bytes.to_le_bytes());
        for sample in pcm {
            packet.extend_from_slice(&sample.to_le_bytes());
        }
        self.requests
            .send(packet)
            .map_err(|_| "TinyASR stopped. Try again.")?;
        let result = self
            .replies
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "TinyASR stopped responding. Try again.")??;
        Ok(result.trim().to_owned())
    }
}

impl Drop for Recognizer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// Weighted averaging across sample boundaries keeps 44.1 and 48 kHz devices
// synchronized with the recognizer even when callback sizes vary.
#[derive(Default)]
struct Resampler {
    phase: usize,
    sum: f32,
}

impl Resampler {
    fn push(&mut self, sample: f32, input_rate: usize, out: &mut Vec<i16>) {
        let mut left = RATE;
        while left > 0 {
            let take = left.min(input_rate - self.phase);
            self.sum += sample * take as f32;
            self.phase += take;
            left -= take;
            if self.phase == input_rate {
                out.push(((self.sum / input_rate as f32).clamp(-1., 1.) * 32767.) as i16);
                self.sum = 0.;
                self.phase = 0;
            }
        }
    }
}

type Input = std::result::Result<Vec<i16>, String>;

fn microphone(tx: SyncSender<Input>, selected: Option<&str>) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    let device = match selected {
        Some(name) => host
            .input_devices()?
            .find(|device| device.name().as_deref().ok() == Some(name))
            .ok_or("Microphone disconnected. Choose another input.")?,
        None => host
            .default_input_device()
            .ok_or("No microphone found. Connect one and try again.")?,
    };
    let settings = device.default_input_config()?;
    let config = settings.config();
    let channels = config.channels as usize;
    let rate = config.sample_rate.0 as usize;
    let mut resampler = Resampler::default();
    let mut channel = 0;
    let mut energy = vec![0f32; channels];
    let errors = tx.clone();
    let stream = device.build_input_stream_raw(
        &config,
        settings.sample_format(),
        move |data, _| {
            let mut pcm = Vec::with_capacity(data.len() / channels + 1);
            macro_rules! convert {
                ($ty:ty) => {{
                    let samples = data.as_slice::<$ty>().unwrap();
                    // Some interfaces have only one connected input or a pair
                    // with opposite polarity. Averaging can erase the voice.
                    if channels > 1 {
                        energy.fill(0.);
                        for frame in samples.chunks_exact(channels) {
                            for (e, &v) in energy.iter_mut().zip(frame) {
                                *e += cpal::Sample::to_sample::<f32>(v).powi(2);
                            }
                        }
                        channel = active_channel(&energy, channel);
                    }
                    for &v in samples.iter().skip(channel).step_by(channels) {
                        resampler.push(cpal::Sample::to_sample::<f32>(v), rate, &mut pcm);
                    }
                }};
            }
            match data.sample_format() {
                cpal::SampleFormat::F32 => convert!(f32),
                cpal::SampleFormat::I16 => convert!(i16),
                cpal::SampleFormat::I32 => convert!(i32),
                cpal::SampleFormat::U16 => convert!(u16),
                _ => {
                    let _ = tx.try_send(Err("Unsupported microphone format".into()));
                    return;
                }
            }
            let _ = tx.try_send(Ok(pcm));
        },
        move |err| {
            let _ = errors.try_send(Err(err.to_string()));
        },
        None,
    )?;
    stream.play()?;
    Ok(stream)
}

fn active_channel(energy: &[f32], current: usize) -> usize {
    let mut best = current;
    for (i, &value) in energy.iter().enumerate() {
        if value > energy[best] {
            best = i;
        }
    }
    // Avoid switching channels for small differences between stereo mics.
    if energy[best] > energy[current] * 4. {
        best
    } else {
        current
    }
}

#[derive(Default)]
struct Phrase {
    pcm: Vec<i16>,
    voiced: usize,
    silence: usize,
    preview: usize,
    noise_floor: f32,
}

impl Phrase {
    fn append(&mut self, samples: &[i16]) -> f32 {
        let energy = samples
            .iter()
            .map(|&s| (s as f32 / 32768.).powi(2))
            .sum::<f32>();
        let rms = (energy / samples.len() as f32).sqrt();
        self.pcm.extend_from_slice(samples);
        // Raw WASAPI levels can be far lower than a browser's gain-controlled
        // microphone. Follow background noise slowly up and quickly down.
        let rate = if rms < self.noise_floor { 0.25 } else { 0.01 };
        self.noise_floor += (rms - self.noise_floor) * rate;
        let threshold = (self.noise_floor * 2.).clamp(0.00025, 0.009);
        if rms > threshold {
            self.voiced += samples.len();
            self.silence = 0;
        } else {
            self.silence += samples.len();
            if self.voiced == 0 && self.pcm.len() > RATE / 4 {
                self.pcm.drain(..self.pcm.len() - RATE / 5);
            }
        }
        (rms * 12.).sqrt().min(1.)
    }

    fn ended(&self) -> bool {
        self.pcm.len() >= MAX_PHRASE || (self.voiced > 0 && self.silence >= PAUSE)
    }

    fn needs_preview(&self) -> bool {
        let interval = if self.preview == 0 {
            RATE / 2
        } else {
            RATE / 5
        };
        // One last preview after the voice stops so the last word appears
        // without waiting for the full pause timeout.
        let tail =
            self.silence >= RATE / 5 && self.preview < self.pcm.len().saturating_sub(self.silence);
        self.voiced >= RATE / 10
            && (tail || (self.silence < RATE / 8 && self.pcm.len() - self.preview >= interval))
    }

    fn publish(
        &mut self,
        recognizer: &Recognizer,
        tx: &Sender<Event>,
        complete: bool,
    ) -> Result<()> {
        if self.voiced >= 1280 {
            let text = recognizer.transcribe(&self.pcm)?;
            if complete || !text.is_empty() {
                tx.send(Event::Caption(text, complete))?;
            }
            self.preview = self.pcm.len();
        }
        if complete {
            *self = Self {
                noise_floor: self.noise_floor,
                ..Self::default()
            };
        }
        Ok(())
    }
}

fn run(tx: &Sender<Event>, stop: &AtomicBool, device: Option<&str>) -> Result<()> {
    let root = runtime()?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let recognizer = Recognizer::new(&root)?;
    let (input, rx) = mpsc::sync_channel(256);
    let mut stream = None;
    if let Some(path) = env::var_os("SOUNDLINE_TEST_WAV") {
        let reader = hound::WavReader::open(path)?;
        let spec = reader.spec();
        if spec.channels != 1 || spec.sample_rate != RATE as u32 || spec.bits_per_sample != 16 {
            return Err("Expected 16 kHz mono PCM16 WAV".into());
        }
        thread::spawn(move || {
            let mut samples = reader.into_samples::<i16>();
            loop {
                let block = samples
                    .by_ref()
                    .take(320)
                    .collect::<hound::Result<Vec<_>>>();
                if matches!(&block, Ok(s) if s.is_empty())
                    || input.send(block.map_err(|e| e.to_string())).is_err()
                {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
    } else {
        stream = Some(microphone(input, device)?);
    }
    tx.send(Event::Ready)?;
    let mut phrase = Phrase::default();
    let mut last_input = Instant::now();
    let mut has_signal = false;
    loop {
        let stopping = stop.load(Ordering::Relaxed);
        if stopping {
            // Inference may have been running when Stop was clicked. Flush
            // the already captured tail before submitting the final phrase.
            drop(stream.take());
        }
        let next = match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(data) => data,
            Err(_) if stopping => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last_input.elapsed() > Duration::from_secs(3) {
                    return Err("No microphone input. Check Windows microphone access or select another input.".into());
                }
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        last_input = Instant::now();
        // Consume queued audio first, avoiding stale drafts after a slow inference.
        let mut peak = 0f32;
        for data in std::iter::once(next).chain(rx.try_iter().take(256)) {
            for chunk in data?.chunks(160) {
                peak = peak.max(phrase.append(chunk));
                has_signal |= phrase.voiced > 0;
                if phrase.ended() {
                    phrase.publish(&recognizer, tx, true)?;
                }
            }
        }
        tx.send(Event::Level(peak))?;
        if stopping {
            break;
        }
        if !stop.load(Ordering::Relaxed) && phrase.needs_preview() {
            phrase.publish(&recognizer, tx, false)?;
        }
    }
    drop(stream);
    if !has_signal {
        return Err(
            "No signal. Unmute the mic, raise its input volume or select another input.".into(),
        );
    }
    phrase.publish(&recognizer, tx, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Set SOUNDLINE_TEST_WAV to a 16 kHz mono PCM16 speech recording"]
    fn fixture_transcription() {
        assert!(env::var_os("SOUNDLINE_TEST_WAV").is_some());
        let session = start(None);
        let mut captions = vec![];
        loop {
            match session
                .events
                .recv_timeout(Duration::from_secs(40))
                .unwrap()
            {
                Event::Caption(text, true) if !text.is_empty() => captions.push(text),
                Event::Error(error) => panic!("{error}"),
                Event::Stopped => break,
                _ => {}
            }
        }
        assert!(!captions.is_empty(), "No final captions");
        println!("{}", captions.join(" "));
    }

    #[test]
    #[ignore = "Set SOUNDLINE_TEST_WAV to a 16 kHz mono PCM16 speech recording"]
    fn quiet_fixture_transcription() {
        let recognizer = Recognizer::new(&runtime().unwrap()).unwrap();
        let reader = hound::WavReader::open(env::var_os("SOUNDLINE_TEST_WAV").unwrap()).unwrap();
        let quiet: Vec<i16> = reader
            .into_samples::<i16>()
            .map(|s| s.unwrap() / 20)
            .collect();
        let (tx, rx) = mpsc::channel();
        let mut phrase = Phrase::default();
        for chunk in quiet.chunks(160) {
            phrase.append(chunk);
            if phrase.ended() {
                phrase.publish(&recognizer, &tx, true).unwrap();
            }
        }
        phrase.publish(&recognizer, &tx, true).unwrap();
        assert!(
            rx.try_iter()
                .any(|event| matches!(event, Event::Caption(text, true) if !text.is_empty()))
        );
    }

    #[test]
    fn handles_leading_silence_and_sends_one_tail_preview() {
        let mut phrase = Phrase::default();
        for _ in 0..250 {
            phrase.append(&[0; 160]);
            assert!(!phrase.needs_preview());
        }
        phrase.append(&[3000; RATE / 2]);
        phrase.append(&[0; RATE / 4]);
        assert!(phrase.needs_preview());
        phrase.preview = phrase.pcm.len();
        phrase.append(&[0; RATE / 2]);
        assert!(!phrase.needs_preview());
    }

    #[test]
    fn prefers_connected_channels_without_stereo_flapping() {
        assert_eq!(active_channel(&[0., 1.], 0), 1);
        assert_eq!(active_channel(&[1., 0.8], 1), 1);
        assert_eq!(active_channel(&[1., 0.], 1), 0);
    }

    #[test]
    fn quiet_speech_above_noise_floor_reaches_preview() {
        let mut phrase = Phrase::default();
        for _ in 0..100 {
            phrase.append(&[3; 160]);
        }
        assert_eq!(phrase.voiced, 0);
        for n in 0..60 {
            phrase.append(&[if n % 4 == 0 { 6 } else { 75 }; 160]);
        }
        assert!(phrase.needs_preview());
        for _ in 0..50 {
            phrase.append(&[3; 160]);
        }
        assert!(phrase.ended());
    }

    #[test]
    fn resample_one_second() {
        for rate in [8000, 16000, 44100, 48000] {
            let mut resampler = Resampler::default();
            let mut out = vec![];
            for _ in 0..rate {
                resampler.push(0.5, rate, &mut out);
            }
            assert_eq!(out.len(), RATE);
            assert!(out.iter().all(|&s| s == 16383));
        }
    }

    #[test]
    fn short_pauses_do_not_split_long_phrases() {
        let mut phrase = Phrase::default();
        for _ in 0..4 {
            phrase.append(&[4000; RATE]);
            phrase.append(&[0; RATE * 490 / 1000]);
            assert!(!phrase.ended());
        }
        phrase.append(&[0; RATE * 10 / 1000]);
        assert!(phrase.ended());
    }

    #[test]
    fn pause_ends_phrase_after_preview() {
        let mut phrase = Phrase::default();
        phrase.append(&[0; RATE]);
        assert!(!phrase.ended());
        phrase.append(&[4000; 9600]);
        assert!(phrase.needs_preview());
        phrase.preview = phrase.pcm.len();
        phrase.append(&[0; RATE * 490 / 1000]);
        assert!(!phrase.ended());
        phrase.append(&[0; RATE * 10 / 1000]);
        assert!(phrase.ended());
        assert!(!phrase.needs_preview());
    }
}
