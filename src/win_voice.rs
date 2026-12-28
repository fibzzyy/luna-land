//! Local offline Voice Type engine (Whisper.cpp out-of-process + native WinMM 16 kHz PCM capture).
//! Keeps Luna Land idle RAM strictly under 5 MB: zero AI weights loaded into the Luna Land process.

use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

pub const WHISPER_BIN_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip";
pub const WHISPER_BIN_SHA256: &str =
    "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b";
pub const WHISPER_MODEL_TINY_URL: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin";

fn verify_sha256(path: &Path, expected: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};

    let bytes = std::fs::read(path).map_err(|e| format!("Cannot read downloaded file: {e}"))?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != expected {
        let _ = std::fs::remove_file(path);
        return Err(format!(
            "Downloaded file checksum mismatch (expected {expected}, got {actual})"
        ));
    }
    Ok(())
}

pub fn voice_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("voice")
}

pub fn whisper_cli_path(data_dir: &Path) -> Option<PathBuf> {
    let dir = voice_dir(data_dir);
    for candidate in [
        dir.join("whisper-cli.exe"),
        dir.join("Release").join("whisper-cli.exe"),
        dir.join("bin").join("whisper-cli.exe"),
        dir.join("main.exe"),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                let c = p.join("whisper-cli.exe");
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    None
}

pub fn whisper_model_path(data_dir: &Path) -> Option<PathBuf> {
    let dir = voice_dir(data_dir);
    for name in ["ggml-base.bin", "ggml-tiny.bin", "ggml-small.bin"] {
        let p = dir.join(name);
        if p.is_file() && p.metadata().is_ok_and(|m| m.len() > 20 * 1024 * 1024) {
            return Some(p);
        }
    }
    None
}

pub fn is_local_ai_ready(data_dir: &Path) -> bool {
    whisper_cli_path(data_dir).is_some() && whisper_model_path(data_dir).is_some()
}

pub fn install_local_ai<F: Fn(u8, &str)>(data_dir: &Path, on_progress: F) -> Result<(), String> {
    let dir = voice_dir(data_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create voice folder: {e}"))?;

    if whisper_cli_path(data_dir).is_none() {
        on_progress(2, "engine");
        let zip_path = dir.join("whisper-bin-x64.zip");
        crate::updater::https_download_to_file(WHISPER_BIN_URL, &zip_path, 120_000, |pct| {
            on_progress((pct / 5).clamp(2, 20), "engine");
        })?;
        verify_sha256(&zip_path, WHISPER_BIN_SHA256)?;
        on_progress(22, "extract");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let status = std::process::Command::new("tar.exe")
                .args(["-xf", &zip_path.to_string_lossy(), "-C", &dir.to_string_lossy()])
                .creation_flags(0x0800_0000)
                .status()
                .map_err(|e| format!("Failed extracting Whisper runtime: {e}"))?;
            let _ = std::fs::remove_file(&zip_path);
            if !status.success() {
                return Err("Failed unpacking Whisper runtime zip".into());
            }
        }
        if whisper_cli_path(data_dir).is_none() {
            return Err("whisper-cli.exe not found after extraction".into());
        }
    }

    if whisper_model_path(data_dir).is_none() {
        on_progress(25, "model");
        let model_dest = dir.join("ggml-tiny.bin");
        crate::updater::https_download_to_file(
            WHISPER_MODEL_TINY_URL,
            &model_dest,
            300_000,
            |pct| {
                let overall = 25 + ((pct as u16 * 74) / 100) as u8;
                on_progress(overall.min(99), "model");
            },
        )?;
    }

    on_progress(100, "ready");
    Ok(())
}

pub fn clean_transcript(raw: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for line in raw.lines() {
        let mut s = line.trim().to_string();
        // Strip bracketed non-speech Whisper markers like [BLANK_AUDIO], (music), [inaudible]
        loop {
            if let Some(a) = s.find('[') {
                if let Some(rel) = s[a + 1..].find(']') {
                    let b = a + 1 + rel;
                    s.replace_range(a..=b, " ");
                    continue;
                }
            }
            let mut stripped_paren = false;
            let mut search_from = 0usize;
            while let Some(rel_a) = s[search_from..].find('(') {
                let a = search_from + rel_a;
                let Some(rel_b) = s[a + 1..].find(')') else {
                    break;
                };
                let b = a + 1 + rel_b;
                let inner = s[a + 1..b].to_ascii_lowercase();
                if inner.contains("music")
                    || inner.contains("musik")
                    || inner.contains("blank")
                    || inner.contains("applause")
                    || inner.contains("silence")
                    || inner.contains("noise")
                    || inner.contains("laughter")
                {
                    s.replace_range(a..=b, " ");
                    stripped_paren = true;
                    break;
                }
                search_from = b + 1;
            }
            if stripped_paren {
                continue;
            }
            break;
        }
        let collapsed: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            parts.push(collapsed);
        }
    }
    let merged = parts.join(" ");
    let trimmed = merged.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Capitalize first letter cleanly without mutating abbreviations
    let mut chars = trimmed.chars();
    match chars.next() {
        Some(first) if first.is_lowercase() => {
            format!("{}{}", first.to_uppercase(), chars.as_str())
        }
        _ => trimmed.to_string(),
    }
}

pub fn transcribe_wav_local(data_dir: &Path, wav_path: &Path, lang_hint: &str) -> Result<String, String> {
    let Some(cli) = whisper_cli_path(data_dir) else {
        return Err("Local AI engine not installed yet".into());
    };
    let Some(model) = whisper_model_path(data_dir) else {
        return Err("Local AI model not installed yet".into());
    };
    let lang = match lang_hint {
        "id" | "en" => lang_hint,
        _ => "auto",
    };

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let out_prefix = wav_path.with_extension("out");
        let out_txt = wav_path.with_extension("out.txt");
        let _ = std::fs::remove_file(&out_txt);

        let mut cmd = std::process::Command::new(&cli);
        if let Some(parent) = cli.parent() {
            cmd.current_dir(parent);
        }
        let output = cmd
            .args([
                "-m",
                &model.to_string_lossy(),
                "-f",
                &wav_path.to_string_lossy(),
                "-l",
                lang,
                "-nt",
                "-otxt",
                "-of",
                &out_prefix.to_string_lossy(),
                "-np",
            ])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("Failed starting Whisper: {e}"))?;

        let raw_text = if out_txt.is_file() {
            let txt = std::fs::read_to_string(&out_txt).unwrap_or_default();
            let _ = std::fs::remove_file(&out_txt);
            txt
        } else {
            String::from_utf8_lossy(&output.stdout).into_owned()
        };

        if !output.status.success() && raw_text.trim().is_empty() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let brief = stderr.lines().last().unwrap_or("Transcription failed").trim();
            return Err(format!("Local AI error: {brief}"));
        }
        Ok(clean_transcript(&raw_text))
    }
    #[cfg(not(windows))]
    {
        let _ = (cli, model, lang, wav_path);
        Err("Voice Type is Windows-only".into())
    }
}

pub fn has_speech_energy(samples: &[i16]) -> bool {
    if samples.is_empty() {
        return false;
    }
    let mut peak: i32 = 0;
    let mut sum_sq = 0.0f64;
    for &s in samples {
        let a = (s as i32).abs();
        if a > peak {
            peak = a;
        }
        let nf = s as f64 / 32768.0;
        sum_sq += nf * nf;
    }
    let rms = (sum_sq / samples.len() as f64).sqrt();
    peak >= 360 || rms >= 0.0035
}

pub fn write_pcm16_mono_wav(path: &Path, sample_rate: u32, samples: &[i16]) -> Result<(), String> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // BlockAlign
    out.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, out).map_err(|e| format!("Cannot save voice recording: {e}"))
}

pub struct VoiceRecorder {
    stop_flag: Arc<AtomicBool>,
    level_bits: Arc<AtomicU32>,
    samples: Arc<Mutex<Vec<i16>>>,
    error: Arc<Mutex<Option<String>>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl VoiceRecorder {
    pub fn start() -> Result<Self, String> {
        #[cfg(windows)]
        {
            let stop_flag = Arc::new(AtomicBool::new(false));
            let level_bits = Arc::new(AtomicU32::new(0));
            let samples = Arc::new(Mutex::new(Vec::<i16>::with_capacity(16_000 * 15)));
            let error = Arc::new(Mutex::new(None));

            let sf = stop_flag.clone();
            let lb = level_bits.clone();
            let sp = samples.clone();
            let er = error.clone();

            let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);

            let handle = std::thread::Builder::new()
                .name("voice-rec".into())
                .spawn(move || {
                    if let Err(e) = imp::record_loop(sf, lb, sp, ready_tx) {
                        *er.lock().unwrap() = Some(e);
                    }
                })
                .map_err(|e| format!("Cannot spawn recorder thread: {e}"))?;

            match ready_rx.recv_timeout(std::time::Duration::from_secs(2)) {
                Ok(Ok(())) => Ok(Self {
                    stop_flag,
                    level_bits,
                    samples,
                    error,
                    handle: Some(handle),
                }),
                Ok(Err(e)) => {
                    let _ = handle.join();
                    Err(e)
                }
                Err(_) => {
                    // Detach the hung audio driver thread instead of blocking the UI thread.
                    stop_flag.store(true, Ordering::Release);
                    drop(handle);
                    Err("Microphone open timed out".into())
                }
            }
        }
        #[cfg(not(windows))]
        {
            Err("Voice capture is Windows-only".into())
        }
    }

    pub fn current_level(&self) -> f32 {
        f32::from_bits(self.level_bits.load(Ordering::Relaxed))
    }

    pub fn stop_and_take_samples(mut self) -> Result<Vec<i16>, String> {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        if let Some(err) = self.error.lock().unwrap().take() {
            return Err(err);
        }
        let mut guard = self.samples.lock().unwrap();
        Ok(std::mem::take(&mut *guard))
    }
}

impl Drop for VoiceRecorder {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    };

    const WAVE_FORMAT_PCM: u16 = 1;
    const WAVE_MAPPER: u32 = u32::MAX;
    const CALLBACK_NULL: u32 = 0;
    const WHDR_DONE: u32 = 0x0000_0001;

    #[repr(C)]
    struct WaveFormatEx {
        w_format_tag: u16,
        n_channels: u16,
        n_samples_per_sec: u32,
        n_avg_bytes_per_sec: u32,
        n_block_align: u16,
        w_bits_per_sample: u16,
        cb_size: u16,
    }

    #[repr(C)]
    struct WaveHdr {
        lp_data: *mut u8,
        dw_buffer_length: u32,
        dw_bytes_recorded: u32,
        dw_user: usize,
        dw_flags: u32,
        dw_loops: u32,
        lp_next: *mut WaveHdr,
        reserved: usize,
    }

    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveInOpen(
            phwi: *mut *mut c_void,
            u_device_id: u32,
            pwfx: *const WaveFormatEx,
            dw_callback: usize,
            dw_instance: usize,
            fdw_open: u32,
        ) -> u32;
        fn waveInPrepareHeader(hwi: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInUnprepareHeader(hwi: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInAddBuffer(hwi: *mut c_void, pwh: *mut WaveHdr, cbwh: u32) -> u32;
        fn waveInStart(hwi: *mut c_void) -> u32;
        fn waveInStop(hwi: *mut c_void) -> u32;
        fn waveInReset(hwi: *mut c_void) -> u32;
        fn waveInClose(hwi: *mut c_void) -> u32;
    }

    pub fn record_loop(
        stop_flag: Arc<AtomicBool>,
        level_bits: Arc<AtomicU32>,
        samples: Arc<Mutex<Vec<i16>>>,
        ready_tx: std::sync::mpsc::SyncSender<Result<(), String>>,
    ) -> Result<(), String> {
        let fmt = WaveFormatEx {
            w_format_tag: WAVE_FORMAT_PCM,
            n_channels: 1,
            n_samples_per_sec: 16_000,
            n_avg_bytes_per_sec: 32_000,
            n_block_align: 2,
            w_bits_per_sample: 16,
            cb_size: 0,
        };
        let mut hwi: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { waveInOpen(&mut hwi, WAVE_MAPPER, &fmt, 0, 0, CALLBACK_NULL) };
        if rc != 0 || hwi.is_null() {
            let msg = format!("Cannot open microphone (WinMM err {rc})");
            let _ = ready_tx.send(Err(msg.clone()));
            return Err(msg);
        }

        // 4 rolling buffers of 60ms each (960 samples = 1920 bytes)
        const BUF_COUNT: usize = 4;
        const CHUNK_SAMPLES: usize = 960;
        const CHUNK_BYTES: usize = CHUNK_SAMPLES * 2;
        let mut buffers: Vec<Vec<u8>> = (0..BUF_COUNT).map(|_| vec![0u8; CHUNK_BYTES]).collect();
        let mut hdrs: Vec<WaveHdr> = buffers
            .iter_mut()
            .map(|b| WaveHdr {
                lp_data: b.as_mut_ptr(),
                dw_buffer_length: CHUNK_BYTES as u32,
                dw_bytes_recorded: 0,
                dw_user: 0,
                dw_flags: 0,
                dw_loops: 0,
                lp_next: std::ptr::null_mut(),
                reserved: 0,
            })
            .collect();

        let hdr_sz = std::mem::size_of::<WaveHdr>() as u32;
        unsafe {
            for hdr in &mut hdrs {
                waveInPrepareHeader(hwi, hdr, hdr_sz);
                waveInAddBuffer(hwi, hdr, hdr_sz);
            }
            if waveInStart(hwi) != 0 {
                waveInReset(hwi);
                for hdr in &mut hdrs {
                    waveInUnprepareHeader(hwi, hdr, hdr_sz);
                }
                waveInClose(hwi);
                let msg = "Failed starting microphone capture".to_string();
                let _ = ready_tx.send(Err(msg.clone()));
                return Err(msg);
            }
        }
        let _ = ready_tx.send(Ok(()));

        // Cap at 60 seconds to prevent runaway memory usage if user forgets
        const MAX_SAMPLES: usize = 16_000 * 60;
        let mut smooth_lvl = 0.0f32;
        while !stop_flag.load(Ordering::Acquire) {
            let mut got_any = false;
            for i in 0..BUF_COUNT {
                let flags = unsafe { std::ptr::read_volatile(&hdrs[i].dw_flags) };
                if (flags & WHDR_DONE) != 0 {
                    got_any = true;
                    let recorded = (hdrs[i].dw_bytes_recorded as usize).min(CHUNK_BYTES);
                    hdrs[i].dw_bytes_recorded = 0;
                    let count = recorded / 2;
                    if count > 0 {
                        let mut sum_sq = 0.0f64;
                        let mut guard = samples.lock().unwrap();
                        let allow = MAX_SAMPLES.saturating_sub(guard.len());
                        let take_n = count.min(allow);
                        for k in 0..count {
                            let s = i16::from_le_bytes([buffers[i][k * 2], buffers[i][k * 2 + 1]]);
                            let nf = s as f64 / 32768.0;
                            sum_sq += nf * nf;
                            if k < take_n {
                                guard.push(s);
                            }
                        }
                        let rms = (sum_sq / count as f64).sqrt() as f32;
                        let target = (rms * 6.5).clamp(0.0, 1.0);
                        smooth_lvl = smooth_lvl * 0.45 + target * 0.55;
                        level_bits.store(smooth_lvl.to_bits(), Ordering::Relaxed);
                        if guard.len() >= MAX_SAMPLES {
                            stop_flag.store(true, Ordering::Release);
                        }
                    }
                    if !stop_flag.load(Ordering::Acquire) {
                        unsafe {
                            waveInAddBuffer(hwi, &mut hdrs[i], hdr_sz);
                        }
                    }
                }
            }
            if !got_any {
                std::thread::sleep(std::time::Duration::from_millis(12));
            }
        }

        unsafe {
            waveInStop(hwi);
            waveInReset(hwi);
            // Collect any partially recorded tail buffer before unpreparing
            for i in 0..BUF_COUNT {
                let recorded = (hdrs[i].dw_bytes_recorded as usize).min(CHUNK_BYTES);
                if (hdrs[i].dw_flags & WHDR_DONE) != 0 && recorded >= 2 {
                    let count = recorded / 2;
                    let mut guard = samples.lock().unwrap();
                    for k in 0..count {
                        if guard.len() >= MAX_SAMPLES {
                            break;
                        }
                        guard.push(i16::from_le_bytes([buffers[i][k * 2], buffers[i][k * 2 + 1]]));
                    }
                }
                waveInUnprepareHeader(hwi, &mut hdrs[i], hdr_sz);
            }
            waveInClose(hwi);
        }
        level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_transcript_strips_blank_audio_and_capitalizes() {
        assert_eq!(clean_transcript("  [BLANK_AUDIO]  "), "");
        assert_eq!(
            clean_transcript("  halo semuanya (music) ini tes suara lokal  "),
            "Halo semuanya ini tes suara lokal"
        );
        assert_eq!(clean_transcript("hello world\nfrom luna land"), "Hello world from luna land");
        assert_eq!(clean_transcript("tes ) dulu (music) jalan"), "Tes ) dulu jalan");
    }

    #[test]
    fn speech_energy_rejects_silence_and_accepts_voice() {
        assert!(!has_speech_energy(&[]));
        assert!(!has_speech_energy(&vec![0i16; 16_000]));
        assert!(!has_speech_energy(&vec![25i16; 16_000]));
        let mut speech = vec![0i16; 16_000];
        for (i, s) in speech.iter_mut().enumerate().take(4000) {
            *s = (((i as f32 * 0.15).sin()) * 2400.0) as i16;
        }
        assert!(has_speech_energy(&speech));
    }

    #[test]
    fn wav_writer_creates_valid_header() {
        let tmp = std::env::temp_dir().join("luna_voice_test.wav");
        let samples = vec![0i16; 320];
        write_pcm16_mono_wav(&tmp, 16_000, &samples).unwrap();
        let bytes = std::fs::read(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(bytes.len(), 44 + 640);
    }
}
