use chrono::Local;
use rusty_flac::Encoder;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use wasapi::{
    initialize_mta, AudioClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode,
    WaveFormat,
};

#[derive(Clone, Debug)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_fxsound: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CaptureFormatInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub source_bits: u16,
    pub flac_bits: u32,
    pub is_float: bool,
}

pub struct SharedState {
    pub is_recording: AtomicBool,
    pub is_paused: AtomicBool,
    pub stop_requested: AtomicBool,
    pub frames_captured: AtomicU64,
    pub sample_rate: AtomicU32,
    pub peak_left_bits: AtomicU32,
    pub peak_right_bits: AtomicU32,
    pub active_format: Mutex<Option<CaptureFormatInfo>>,
    pub last_saved_name: Mutex<Option<String>>,
    pub last_error: Mutex<Option<String>>,
}

impl SharedState {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            is_recording: AtomicBool::new(false),
            is_paused: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            frames_captured: AtomicU64::new(0),
            sample_rate: AtomicU32::new(48000),
            peak_left_bits: AtomicU32::new(0.0f32.to_bits()),
            peak_right_bits: AtomicU32::new(0.0f32.to_bits()),
            active_format: Mutex::new(None),
            last_saved_name: Mutex::new(None),
            last_error: Mutex::new(None),
        })
    }

    pub fn set_peaks(&self, left: f32, right: f32) {
        self.peak_left_bits.store(left.to_bits(), Ordering::Relaxed);
        self.peak_right_bits
            .store(right.to_bits(), Ordering::Relaxed);
    }

    pub fn peaks(&self) -> (f32, f32) {
        let l = f32::from_bits(self.peak_left_bits.load(Ordering::Relaxed));
        let r = f32::from_bits(self.peak_right_bits.load(Ordering::Relaxed));
        (l, r)
    }
}

pub fn recordings_dir() -> PathBuf {
    let base = dirs::audio_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("Grabaciones")
}

/// Enumerate active Windows render endpoints, prioritizing FxSound (clean pre-FX virtual output).
/// Runs on a dedicated thread so COM MTA initialization never conflicts with winit's STA UI thread.
pub fn list_render_devices() -> Result<Vec<AudioDeviceInfo>, String> {
    thread::spawn(|| list_render_devices_mta())
        .join()
        .map_err(|_| "Device enumeration thread panicked".to_string())?
}

fn list_render_devices_mta() -> Result<Vec<AudioDeviceInfo>, String> {
    let _ = initialize_mta();

    let enumerator = DeviceEnumerator::new().map_err(|e| format!("DeviceEnumerator: {e}"))?;
    let default_id = enumerator
        .get_default_device(Direction::Render)
        .ok()
        .and_then(|d| d.get_id().ok());

    let collection = enumerator
        .get_device_collection(Direction::Render)
        .map_err(|e| format!("DeviceCollection: {e}"))?;

    let mut devices = Vec::new();
    for item in &collection {
        if let Ok(dev) = item {
            let id = dev.get_id().unwrap_or_default();
            let name = dev
                .get_friendlyname()
                .unwrap_or_else(|_| "Unknown Audio Device".to_string());
            let is_default = default_id.as_deref() == Some(id.as_str());
            let is_fxsound = name.to_lowercase().contains("fxsound");
            devices.push(AudioDeviceInfo {
                id,
                name,
                is_default,
                is_fxsound,
            });
        }
    }

    // Sort: FxSound first (clean pre-FX signal), then default render device, then alphabetical.
    devices.sort_by(|a, b| {
        b.is_fxsound
            .cmp(&a.is_fxsound)
            .then_with(|| b.is_default.cmp(&a.is_default))
            .then_with(|| a.name.cmp(&b.name))
    });

    Ok(devices)
}

fn find_render_device_by_id(target_id: &str) -> Result<Device, String> {
    let enumerator = DeviceEnumerator::new().map_err(|e| format!("DeviceEnumerator: {e}"))?;
    let collection = enumerator
        .get_device_collection(Direction::Render)
        .map_err(|e| format!("DeviceCollection: {e}"))?;

    for item in &collection {
        if let Ok(dev) = item {
            if let Ok(id) = dev.get_id() {
                if id == target_id {
                    return Ok(dev);
                }
            }
        }
    }
    Err("Selected audio device is no longer available".to_string())
}

pub fn start_recording(
    device_id: String,
    shared: Arc<SharedState>,
) -> Result<JoinHandle<()>, String> {
    shared.stop_requested.store(false, Ordering::SeqCst);
    shared.is_paused.store(false, Ordering::SeqCst);
    shared.frames_captured.store(0, Ordering::SeqCst);
    shared.set_peaks(0.0, 0.0);
    *shared.last_error.lock().unwrap() = None;

    let handle = thread::Builder::new()
        .name("wasapi-flac-capture".to_string())
        .spawn(move || {
            if let Err(err) = run_capture_loop(&device_id, &shared) {
                *shared.last_error.lock().unwrap() = Some(err);
            }
            shared.is_recording.store(false, Ordering::SeqCst);
            shared.is_paused.store(false, Ordering::SeqCst);
            shared.set_peaks(0.0, 0.0);
        })
        .map_err(|e| format!("Failed to spawn audio thread: {e}"))?;

    Ok(handle)
}

fn format_duration_tag(total_secs: u64) -> String {
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours:02}h{mins:02}m{secs:02}s")
    } else {
        format!("{mins:02}m{secs:02}s")
    }
}

fn inspect_format(fmt: &WaveFormat) -> Result<CaptureFormatInfo, String> {
    let sample_rate = fmt.get_samplespersec();
    let channels = fmt.get_nchannels();
    let store_bits = fmt.get_bitspersample();
    let valid_bits = fmt.get_validbitspersample();
    let effective_bits = if valid_bits > 0 && valid_bits <= store_bits {
        valid_bits
    } else {
        store_bits
    };
    let sample_type = fmt
        .get_subformat()
        .map_err(|e| format!("Unsupported WaveFormat subformat: {e}"))?;

    let is_float = matches!(sample_type, SampleType::Float);
    let flac_bits = if is_float {
        // FLAC standard supports up to 24-bit integer PCM; quantize 32-bit float to 24-bit lossless.
        24
    } else if effective_bits <= 16 {
        16
    } else {
        24
    };

    Ok(CaptureFormatInfo {
        sample_rate,
        channels,
        source_bits: effective_bits,
        flac_bits,
        is_float,
    })
}

fn compute_peaks(bytes: &[u8], info: &CaptureFormatInfo, block_align: usize) -> (f32, f32) {
    let ch = info.channels as usize;
    if ch == 0 || block_align == 0 || bytes.is_empty() {
        return (0.0, 0.0);
    }

    let mut max_l: f32 = 0.0;
    let mut max_r: f32 = 0.0;

    if info.is_float && block_align >= ch * 4 {
        for frame in bytes.chunks_exact(block_align) {
            let l = f32::from_le_bytes(frame[0..4].try_into().unwrap()).abs();
            let r = if ch >= 2 {
                f32::from_le_bytes(frame[4..8].try_into().unwrap()).abs()
            } else {
                l
            };
            if l > max_l {
                max_l = l;
            }
            if r > max_r {
                max_r = r;
            }
        }
    } else if !info.is_float && info.source_bits <= 16 && block_align >= ch * 2 {
        for frame in bytes.chunks_exact(block_align) {
            let l = (i16::from_le_bytes(frame[0..2].try_into().unwrap()) as f32 / 32768.0).abs();
            let r = if ch >= 2 {
                (i16::from_le_bytes(frame[2..4].try_into().unwrap()) as f32 / 32768.0).abs()
            } else {
                l
            };
            if l > max_l {
                max_l = l;
            }
            if r > max_r {
                max_r = r;
            }
        }
    }

    (max_l.min(1.0), max_r.min(1.0))
}

fn push_samples_to_encoder(
    encoder: &mut Encoder,
    bytes: &[u8],
    info: &CaptureFormatInfo,
    block_align: usize,
) -> Result<(), String> {
    if bytes.is_empty() {
        return Ok(());
    }

    if info.is_float {
        encoder
            .push_f32le_bytes(bytes)
            .map_err(|e| format!("FLAC encode error: {e}"))?;
        return Ok(());
    }

    if info.flac_bits == 16 && block_align == info.channels as usize * 2 {
        encoder
            .push_s16le_bytes(bytes)
            .map_err(|e| format!("FLAC encode error: {e}"))?;
        return Ok(());
    }

    // Fallback for 24-bit packed (3 bytes) or 32-bit integer PCM containers.
    let ch = info.channels as usize;
    let bytes_per_sample = block_align / ch;
    let mut samples = Vec::with_capacity((bytes.len() / block_align) * ch);

    match bytes_per_sample {
        3 => {
            for s in bytes.chunks_exact(3) {
                let val = ((s[0] as i32) | ((s[1] as i32) << 8) | ((s[2] as i32) << 16)) << 8 >> 8;
                samples.push(val);
            }
        }
        4 => {
            for s in bytes.chunks_exact(4) {
                let val = i32::from_le_bytes(s.try_into().unwrap()) >> 8;
                samples.push(val);
            }
        }
        2 => {
            for s in bytes.chunks_exact(2) {
                let val = i16::from_le_bytes(s.try_into().unwrap()) as i32;
                samples.push(val);
            }
        }
        _ => return Err(format!("Unsupported integer sample width: {bytes_per_sample} bytes")),
    }

    encoder
        .push_interleaved(&samples)
        .map_err(|e| format!("FLAC encode error: {e}"))
}

fn run_capture_loop(device_id: &str, shared: &Arc<SharedState>) -> Result<(), String> {
    initialize_mta()
        .ok()
        .map_err(|e| format!("COM init failed: {e}"))?;

    let device = find_render_device_by_id(device_id)?;
    let mut audio_client: AudioClient = device
        .get_iaudioclient()
        .map_err(|e| format!("get_iaudioclient: {e}"))?;

    // Use the endpoint's exact native mix format (no Windows resampling).
    let mix_format = audio_client
        .get_mixformat()
        .map_err(|e| format!("get_mixformat: {e}"))?;

    let fmt_info = inspect_format(&mix_format)?;
    let block_align = mix_format.get_blockalign() as usize;

    shared
        .sample_rate
        .store(fmt_info.sample_rate, Ordering::SeqCst);
    *shared.active_format.lock().unwrap() = Some(fmt_info.clone());

    let (_def_time, min_time) = audio_client
        .get_device_period()
        .map_err(|e| format!("get_device_period: {e}"))?;

    // Loopback capture on a Direction::Render endpoint uses Direction::Capture here.
    let mode = StreamMode::EventsShared {
        autoconvert: false,
        buffer_duration_hns: min_time,
    };
    audio_client
        .initialize_client(&mix_format, Direction::Capture, mode, None)
        .map_err(|e| format!("initialize_client (loopback): {e}"))?;

    let h_event = audio_client
        .set_get_eventhandle()
        .map_err(|e| format!("set_get_eventhandle: {e}"))?;
    let buffer_frames = audio_client
        .get_buffer_size()
        .map_err(|e| format!("get_buffer_size: {e}"))?;
    let capture_client = audio_client
        .get_audiocaptureclient()
        .map_err(|e| format!("get_audiocaptureclient: {e}"))?;

    let out_dir = recordings_dir();
    fs::create_dir_all(&out_dir).map_err(|e| format!("Create Grabaciones dir: {e}"))?;

    let start_stamp = Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    let temp_path = out_dir.join(format!("._tmp_{start_stamp}.flac"));

    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .read(true)
        .truncate(true)
        .open(&temp_path)
        .map_err(|e| format!("Open output file: {e}"))?;

    let mut writer = BufWriter::with_capacity(64 * 1024, file);
    let mut encoder = Encoder::new(
        fmt_info.sample_rate,
        fmt_info.channels as u32,
        fmt_info.flac_bits,
    )
    .map_err(|e| format!("FLAC encoder init: {e}"))?;
    encoder.set_compression_level(5);

    let placeholder_info = encoder.stream_info_placeholder();
    writer
        .write_all(&placeholder_info.stream_header())
        .map_err(|e| format!("Write FLAC header: {e}"))?;

    let mut sample_queue: VecDeque<u8> =
        VecDeque::with_capacity(block_align * (buffer_frames as usize * 4 + 4096));

    audio_client
        .start_stream()
        .map_err(|e| format!("start_stream: {e}"))?;
    shared.is_recording.store(true, Ordering::SeqCst);

    while !shared.stop_requested.load(Ordering::Relaxed) {
        // Drain all available packets from WASAPI before waiting.
        while let Ok(Some(packet_frames)) = capture_client.get_next_packet_size() {
            if packet_frames == 0 {
                break;
            }
            capture_client
                .read_from_device_to_deque(&mut sample_queue)
                .map_err(|e| format!("read_from_device_to_deque: {e}"))?;
        }

        if !sample_queue.is_empty() {
            let contiguous = sample_queue.make_contiguous();
            let usable_len = (contiguous.len() / block_align) * block_align;
            if usable_len > 0 {
                let slice = &contiguous[..usable_len];
                let (pl, pr) = compute_peaks(slice, &fmt_info, block_align);
                shared.set_peaks(pl, pr);

                if !shared.is_paused.load(Ordering::Relaxed) {
                    push_samples_to_encoder(&mut encoder, slice, &fmt_info, block_align)?;
                    let frames_in_chunk = (usable_len / block_align) as u64;
                    shared
                        .frames_captured
                        .fetch_add(frames_in_chunk, Ordering::Relaxed);

                    for frame in encoder.take_frames() {
                        writer
                            .write_all(&frame.data)
                            .map_err(|e| format!("Write FLAC frame: {e}"))?;
                    }
                }
                sample_queue.drain(..usable_len);
            }
        }

        // Short wait so silence does not stall or error out, and Stop responds immediately.
        let _ = h_event.wait_for_event(50);
    }

    let _ = audio_client.stop_stream();

    // Flush remaining frames and patch STREAMINFO with exact total samples and MD5.
    let (tail_frames, final_info) = encoder.finish_frames();
    for frame in tail_frames {
        writer
            .write_all(&frame.data)
            .map_err(|e| format!("Write tail FLAC frame: {e}"))?;
    }
    writer
        .flush()
        .map_err(|e| format!("Flush FLAC writer: {e}"))?;

    let mut file: File = writer
        .into_inner()
        .map_err(|e| format!("Unwrap BufWriter: {e}"))?;
    file.seek(SeekFrom::Start(8))
        .map_err(|e| format!("Seek FLAC STREAMINFO: {e}"))?;
    file.write_all(&final_info.to_bytes())
        .map_err(|e| format!("Patch FLAC STREAMINFO: {e}"))?;
    file.sync_all().map_err(|e| format!("Sync file: {e}"))?;
    drop(file);

    // Rename file using exact recorded duration.
    let total_frames = shared.frames_captured.load(Ordering::Relaxed);
    let sr = fmt_info.sample_rate.max(1) as u64;
    let total_secs = total_frames / sr;
    let dur_tag = format_duration_tag(total_secs);
    let final_name = format!("{start_stamp}__{dur_tag}.flac");
    let final_path = out_dir.join(&final_name);

    fs::rename(&temp_path, &final_path).map_err(|e| format!("Rename FLAC file: {e}"))?;
    *shared.last_saved_name.lock().unwrap() = Some(final_name);

    Ok(())
}
