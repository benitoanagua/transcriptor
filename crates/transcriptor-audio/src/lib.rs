use std::sync::mpsc::SyncSender;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub name: String,
    pub is_default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioInventory {
    pub inputs: Vec<AudioDevice>,
    pub outputs: Vec<AudioDevice>,
    pub input_error: Option<String>,
    pub output_error: Option<String>,
}

impl AudioInventory {
    pub fn discover() -> Self {
        let host = cpal::default_host();
        let default_input = host.default_input_device().and_then(|device| device.name().ok());
        let default_output = host.default_output_device().and_then(|device| device.name().ok());

        let (inputs, input_error) = collect_devices(host.input_devices(), default_input.as_deref());
        let (outputs, output_error) = collect_devices(host.output_devices(), default_output.as_deref());

        Self {
            inputs,
            outputs,
            input_error,
            output_error,
        }
    }
}

/// A block of microphone samples converted to normalized f32 PCM.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioChunk {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
    /// Shared QPC timestamp in 100 ns units on Windows/WASAPI, when available.
    /// CPAL's WASAPI input timestamp and loopback GetBuffer timestamp use this clock.
    pub timestamp_100ns: Option<u64>,
}

/// Snapshot of non-blocking audio delivery counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioCaptureMetricsSnapshot {
    pub dropped_chunks: u64,
    pub disconnected_chunks: u64,
}

/// Thread-safe counters shared by capture callbacks and their controller.
#[derive(Clone, Debug, Default)]
pub struct AudioCaptureMetrics {
    dropped_chunks: Arc<AtomicU64>,
    disconnected_chunks: Arc<AtomicU64>,
}

impl AudioCaptureMetrics {
    pub fn snapshot(&self) -> AudioCaptureMetricsSnapshot {
        AudioCaptureMetricsSnapshot {
            dropped_chunks: self.dropped_chunks.load(Ordering::Relaxed),
            disconnected_chunks: self.disconnected_chunks.load(Ordering::Relaxed),
        }
    }

    fn record_send(&self, result: Result<(), std::sync::mpsc::TrySendError<AudioChunk>>) {
        match result {
            Ok(()) => {}
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                self.dropped_chunks.fetch_add(1, Ordering::Relaxed);
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                self.disconnected_chunks.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Owns a live input stream. Dropping this value stops microphone capture.
pub struct AudioInputCapture {
    _stream: cpal::Stream,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    metrics: AudioCaptureMetrics,
    runtime_error: Arc<Mutex<Option<String>>>,
}

impl AudioInputCapture {
    pub fn metrics(&self) -> AudioCaptureMetricsSnapshot {
        self.metrics.snapshot()
    }

    /// Returns and clears the latest runtime error reported by CPAL.
    pub fn take_error(&self) -> Option<String> {
        self.runtime_error.lock().ok()?.take()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioCaptureError {
    NoInputDevice,
    DeviceNotFound(String),
    Device(String),
    UnsupportedSampleFormat(String),
    Stream(String),
    UnsupportedPlatform,
}

impl std::fmt::Display for AudioCaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoInputDevice => write!(formatter, "No hay un dispositivo de entrada disponible"),
            Self::DeviceNotFound(name) => write!(formatter, "No se encontró el dispositivo: {name}"),
            Self::Device(error) => write!(formatter, "Error al consultar el dispositivo: {error}"),
            Self::UnsupportedSampleFormat(format) => write!(formatter, "Formato de audio no compatible: {format}"),
            Self::Stream(error) => write!(formatter, "No se pudo iniciar la captura: {error}"),
            Self::UnsupportedPlatform => write!(formatter, "La captura loopback WASAPI solo está disponible en Windows"),
        }
    }
}

impl std::error::Error for AudioCaptureError {}

impl AudioInputCapture {
    /// Starts the default microphone. The bounded sender prevents the audio
    /// callback from blocking; full queues drop a chunk rather than stalling audio.
    pub fn start_default(sender: SyncSender<AudioChunk>) -> Result<Self, AudioCaptureError> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or(AudioCaptureError::NoInputDevice)?;
        Self::start_device(device, sender)
    }

    /// Starts a microphone selected by its current system device name.
    pub fn start_named(name: &str, sender: SyncSender<AudioChunk>) -> Result<Self, AudioCaptureError> {
        let host = cpal::default_host();
        let devices = host
            .input_devices()
            .map_err(|error| AudioCaptureError::Device(error.to_string()))?;
        let device = devices
            .into_iter()
            .find(|device| device.name().map(|device_name| device_name == name).unwrap_or(false))
            .ok_or_else(|| AudioCaptureError::DeviceNotFound(name.to_owned()))?;
        Self::start_device(device, sender)
    }

    fn start_device(
        device: cpal::Device,
        sender: SyncSender<AudioChunk>,
    ) -> Result<Self, AudioCaptureError> {
        let device_name = device
            .name()
            .map_err(|error| AudioCaptureError::Device(error.to_string()))?;
        let supported = device
            .default_input_config()
            .map_err(|error| AudioCaptureError::Device(error.to_string()))?;
        let sample_rate = supported.sample_rate().0;
        let channels = supported.channels();
        let sample_format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let metrics = AudioCaptureMetrics::default();
        let runtime_error = Arc::new(Mutex::new(None));
        let error_slot = Arc::clone(&runtime_error);
        let error_callback = move |error: cpal::StreamError| {
            if let Ok(mut slot) = error_slot.lock() {
                *slot = Some(error.to_string());
            }
        };

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let sender = sender.clone();
                let metrics = metrics.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[f32], info| {
                        metrics.record_send(sender.try_send(AudioChunk {
                            samples: data.to_vec(),
                            sample_rate,
                            channels,
                            timestamp_100ns: cpal_capture_timestamp_100ns(info),
                        }));
                    },
                    error_callback,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let sender = sender.clone();
                let metrics = metrics.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[i16], info| {
                        let samples = data.iter().map(|sample| *sample as f32 / 32768.0).collect();
                        metrics.record_send(sender.try_send(AudioChunk {
                            samples,
                            sample_rate,
                            channels,
                            timestamp_100ns: cpal_capture_timestamp_100ns(info),
                        }));
                    },
                    error_callback,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let metrics = metrics.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[u16], info| {
                        let samples = data
                            .iter()
                            .map(|sample| (*sample as f32 - 32768.0) / 32768.0)
                            .collect();
                        metrics.record_send(sender.try_send(AudioChunk {
                            samples,
                            sample_rate,
                            channels,
                            timestamp_100ns: cpal_capture_timestamp_100ns(info),
                        }));
                    },
                    error_callback,
                    None,
                )
            }
            format => return Err(AudioCaptureError::UnsupportedSampleFormat(format.to_string())),
        }
        .map_err(|error| AudioCaptureError::Stream(error.to_string()))?;

        stream
            .play()
            .map_err(|error| AudioCaptureError::Stream(error.to_string()))?;

        Ok(Self {
            _stream: stream,
            device_name,
            sample_rate,
            channels,
            metrics,
            runtime_error,
        })
    }
}

/// Converts CPAL's capture timestamp to QPC 100 ns units.
///
/// On Windows CPAL's WASAPI backend builds StreamInstant from the QPC position
/// returned by GetBuffer. WASAPI loopback's buffer timestamp is expressed in
/// the same units, so both tracks can be compared without inventing a per-track
/// zero point. Returns None on hosts whose StreamInstant cannot be represented
/// as a non-negative timestamp.
fn cpal_capture_timestamp_100ns(info: &cpal::InputCallbackInfo) -> Option<u64> {
    let capture = info.timestamp().capture;
    let qpc_origin = cpal::StreamInstant::new(0, 0);
    let elapsed = capture.duration_since(&qpc_origin)?;
    u64::try_from(elapsed.as_nanos() / 100).ok()
}

fn collect_devices<I>(
    devices: Result<I, cpal::DevicesError>,
    default_name: Option<&str>,
) -> (Vec<AudioDevice>, Option<String>)
where
    I: IntoIterator<Item = cpal::Device>,
{
    match devices {
        Ok(devices) => {
            let mut found = Vec::new();
            for device in devices {
                if let Ok(name) = device.name() {
                    let is_default = default_name == Some(name.as_str());
                    if !found.iter().any(|existing: &AudioDevice| existing.name == name) {
                        found.push(AudioDevice { name, is_default });
                    }
                }
            }
            (found, None)
        }
        Err(error) => (Vec::new(), Some(error.to_string())),
    }
}

/// System-audio loopback capture. All WASAPI/COM objects live and are destroyed
/// on the dedicated worker thread; none cross into the UI thread.
#[cfg(target_os = "windows")]
pub struct AudioLoopbackCapture {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    pub sample_rate: u32,
    pub channels: u16,
    pub device_name: String,
    runtime_error: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    metrics: AudioCaptureMetrics,
}

#[cfg(target_os = "windows")]
impl AudioLoopbackCapture {
    /// Starts loopback capture from the current default render endpoint.
    pub fn start_default(sender: SyncSender<AudioChunk>) -> Result<Self, AudioCaptureError> {
        use std::sync::mpsc;
        use std::sync::{Arc, Mutex};
        use std::sync::atomic::AtomicBool;
        use std::thread;

        let stop = Arc::new(AtomicBool::new(false));
        let runtime_error = Arc::new(Mutex::new(None));
        let metrics = AudioCaptureMetrics::default();
        let worker_stop = Arc::clone(&stop);
        let worker_error = Arc::clone(&runtime_error);
        let worker_metrics = metrics.clone();
        let (startup_tx, startup_rx) = mpsc::sync_channel(1);

        let worker = thread::Builder::new()
            .name("transcriptor-wasapi-loopback".to_owned())
            .spawn(move || {
                wasapi_loopback_worker(sender, worker_stop, worker_error, worker_metrics, startup_tx);
            })
            .map_err(|error| AudioCaptureError::Stream(error.to_string()))?;

        match startup_rx.recv() {
            Ok(Ok(info)) => Ok(Self {
                stop,
                worker: Some(worker),
                sample_rate: info.sample_rate,
                channels: info.channels,
                device_name: info.device_name,
                runtime_error,
                metrics,
            }),
            Ok(Err(error)) => {
                let _ = worker.join();
                Err(AudioCaptureError::Stream(error))
            }
            Err(error) => {
                let _ = worker.join();
                Err(AudioCaptureError::Stream(format!(
                    "El hilo WASAPI terminó durante el inicio: {error}"
                )))
            }
        }
    }

    /// Returns and clears a runtime error reported by the capture worker.
    pub fn take_error(&self) -> Option<String> {
        self.runtime_error.lock().ok()?.take()
    }

    pub fn metrics(&self) -> AudioCaptureMetricsSnapshot {
        self.metrics.snapshot()
    }

    /// Requests stop and waits until the worker has released its COM objects.
    pub fn stop(mut self) {
        self.stop
            .store(true, std::sync::atomic::Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for AudioLoopbackCapture {
    fn drop(&mut self) {
        self.stop
            .store(true, std::sync::atomic::Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(target_os = "windows")]
struct LoopbackInfo {
    sample_rate: u32,
    channels: u16,
    device_name: String,
}

#[cfg(target_os = "windows")]
fn wasapi_loopback_worker(
    sender: SyncSender<AudioChunk>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    runtime_error: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    metrics: AudioCaptureMetrics,
    startup: std::sync::mpsc::SyncSender<Result<LoopbackInfo, String>>,
) {
    let init = wasapi::initialize_mta().ok().map_err(|error| error.to_string());
    if let Err(error) = init {
        let _ = startup.send(Err(format!("No se pudo inicializar COM: {error}")));
        return;
    }

    let setup = wasapi_setup_loopback();
    let (client, capture, info) = match setup {
        Ok(setup) => setup,
        Err(error) => {
            let _ = startup.send(Err(error));
            deinitialize_wasapi_com();
            return;
        }
    };

    if startup.send(Ok(info)).is_err() {
        let _ = client.stop_stream();
        drop(capture);
        drop(client);
        deinitialize_wasapi_com();
        return;
    }

    let capture_result = wasapi_capture_loop(&client, &capture, &sender, &stop, &metrics);
    if let Err(error) = capture_result
        && let Ok(mut slot) = runtime_error.lock()
    {
        *slot = Some(error);
    }

    let _ = client.stop_stream();
    drop(capture);
    drop(client);
    deinitialize_wasapi_com();
}


#[cfg(target_os = "windows")]
fn deinitialize_wasapi_com() {
    // SAFETY: this helper is called only on the worker thread after a successful
    // initialize_mta(), and only after every WASAPI object on that thread is dropped.
    unsafe {
        wasapi::deinitialize();
    }
}

#[cfg(target_os = "windows")]
fn wasapi_setup_loopback(
) -> Result<(wasapi::AudioClient, wasapi::AudioCaptureClient, LoopbackInfo), String> {
    use wasapi::{DeviceEnumerator, Direction, StreamMode};

    let enumerator = DeviceEnumerator::new().map_err(|error| error.to_string())?;
    let device = enumerator
        .get_default_device(Direction::Render)
        .map_err(|error| format!("No hay salida de audio predeterminada: {error}"))?;
    let device_name = device
        .get_friendlyname()
        .map_err(|error| error.to_string())?;
    let mut client = device
        .get_iaudioclient()
        .map_err(|error| error.to_string())?;
    let format = client.get_mixformat().map_err(|error| error.to_string())?;
    let sample_rate = format.get_samplespersec();
    let channels = format.get_nchannels();
    let block_align = format.get_blockalign();
    let bits_per_sample = format.get_bitspersample();
    let sample_type = format.get_subformat().map_err(|error| error.to_string())?;

    if sample_rate == 0 || channels == 0 || block_align == 0 {
        return Err("El dispositivo WASAPI informó un formato de audio inválido".to_owned());
    }
    match (sample_type, bits_per_sample) {
        (wasapi::SampleType::Float, 32) | (wasapi::SampleType::Int, 16 | 32) => {}
        (sample_type, bits) => {
            return Err(format!(
                "Formato loopback no compatible: {sample_type:?}, {bits} bits"
            ));
        }
    }

    // Shared mode captures the system mix from the render endpoint. A 100 ms
    // polling buffer avoids depending on event-handle support across drivers.
    client
        .initialize_client(
            &format,
            Direction::Capture,
            StreamMode::PollingShared {
                autoconvert: false,
                buffer_duration_hns: 1_000_000,
            },
            None,
        )
        .map_err(|error| format!("No se pudo inicializar WASAPI loopback: {error}"))?;
    let capture = client
        .get_audiocaptureclient()
        .map_err(|error| error.to_string())?;
    client
        .start_stream()
        .map_err(|error| format!("No se pudo iniciar WASAPI loopback: {error}"))?;

    // Keep the enumerator/device alive through setup only; the audio client
    // owns the activated endpoint interface after construction.
    drop(device);
    drop(enumerator);

    Ok((
        client,
        capture,
        LoopbackInfo {
            sample_rate,
            channels,
            device_name,
        },
    ))
}

#[cfg(target_os = "windows")]
#[allow(clippy::chunks_exact_to_as_chunks)]
fn wasapi_capture_loop(
    client: &wasapi::AudioClient,
    capture: &wasapi::AudioCaptureClient,
    sender: &SyncSender<AudioChunk>,
    stop: &std::sync::atomic::AtomicBool,
    metrics: &AudioCaptureMetrics,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    let format = client.get_mixformat().map_err(|error| error.to_string())?;
    let sample_rate = format.get_samplespersec();
    let channels = format.get_nchannels();
    let block_align = format.get_blockalign() as usize;
    let bits_per_sample = format.get_bitspersample();
    let sample_type = format.get_subformat().map_err(|error| error.to_string())?;

    while !stop.load(Ordering::Acquire) {
        let packet_frames = capture
            .get_next_packet_size()
            .map_err(|error| format!("Error consultando paquete WASAPI: {error}"))?
            .unwrap_or(0);

        if packet_frames == 0 {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        }

        let byte_count = (packet_frames as usize)
            .checked_mul(block_align)
            .ok_or_else(|| "Tamaño de paquete WASAPI fuera de rango".to_owned())?;
        let mut bytes = vec![0_u8; byte_count];
        let (frames_read, buffer_info) = capture
            .read_from_device(&mut bytes)
            .map_err(|error| format!("Error leyendo paquete WASAPI: {error}"))?;
        let used_bytes = (frames_read as usize)
            .checked_mul(block_align)
            .ok_or_else(|| "Tamaño de lectura WASAPI fuera de rango".to_owned())?;
        bytes.truncate(used_bytes);

        let samples: Vec<f32> = match (sample_type, bits_per_sample) {
            (wasapi::SampleType::Float, 32) => bytes
                .chunks_exact(4)
                .map(|sample| f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]))
                .collect(),
            (wasapi::SampleType::Int, 16) => bytes
                .chunks_exact(2)
                .map(|sample| {
                    i16::from_le_bytes([sample[0], sample[1]]) as f32 / 32768.0
                })
                .collect(),
            (wasapi::SampleType::Int, 32) => bytes
                .chunks_exact(4)
                .map(|sample| {
                    i32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]) as f32
                        / 2_147_483_648.0
                })
                .collect(),
            (sample_type, bits) => {
                return Err(format!(
                    "Formato loopback cambió durante captura: {sample_type:?}, {bits} bits"
                ));
            }
        };

        if !samples.is_empty() {
            let chunk = AudioChunk {
                samples,
                sample_rate,
                channels,
                timestamp_100ns: Some(buffer_info.timestamp),
            };
            // Never block the WASAPI worker on a slow consumer.
            metrics.record_send(sender.try_send(chunk));
            if metrics.snapshot().disconnected_chunks > 0 {
                return Ok(());
            }
        }
    }

    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub struct AudioLoopbackCapture;

#[cfg(not(target_os = "windows"))]
impl AudioLoopbackCapture {
    pub fn start_default(_sender: SyncSender<AudioChunk>) -> Result<Self, AudioCaptureError> {
        Err(AudioCaptureError::UnsupportedPlatform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpal_capture_timestamp_uses_qpc_100ns_units() {
        let info = cpal::InputCallbackInfo::new(cpal::InputStreamTimestamp {
            callback: cpal::StreamInstant::new(12, 500),
            capture: cpal::StreamInstant::new(10, 250_000_000),
        });

        assert_eq!(cpal_capture_timestamp_100ns(&info), Some(102_500_000));
    }

    #[test]
    fn cpal_capture_timestamp_rejects_negative_qpc_values() {
        let info = cpal::InputCallbackInfo::new(cpal::InputStreamTimestamp {
            callback: cpal::StreamInstant::new(1, 0),
            capture: cpal::StreamInstant::new(-1, 0),
        });

        assert_eq!(cpal_capture_timestamp_100ns(&info), None);
    }

    #[test]
    fn inventory_defaults_to_empty_without_discovery() {
        let inventory = AudioInventory::default();
        assert!(inventory.inputs.is_empty());
        assert!(inventory.outputs.is_empty());
        assert!(inventory.input_error.is_none());
        assert!(inventory.output_error.is_none());
    }

    #[test]
    fn audio_chunks_preserve_stream_metadata() {
        let chunk = AudioChunk {
            samples: vec![-1.0, 0.0, 1.0],
            sample_rate: 48_000,
            channels: 1,
            timestamp_100ns: None,
        };
        assert_eq!(chunk.sample_rate, 48_000);
        assert_eq!(chunk.channels, 1);
        assert_eq!(chunk.samples.len(), 3);
    }

    #[test]
    fn capture_errors_have_readable_messages() {
        assert!(AudioCaptureError::NoInputDevice.to_string().contains("entrada"));
        assert!(AudioCaptureError::DeviceNotFound("Mic".into()).to_string().contains("Mic"));
    }

    #[test]
    fn metrics_count_full_and_disconnected_queues() {
        let metrics = AudioCaptureMetrics::default();
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let chunk = || AudioChunk {
            samples: vec![0.0],
            sample_rate: 48_000,
            channels: 1,
            timestamp_100ns: None,
        };

        metrics.record_send(sender.try_send(chunk()));
        metrics.record_send(sender.try_send(chunk()));
        drop(receiver);
        metrics.record_send(sender.try_send(chunk()));

        assert_eq!(
            metrics.snapshot(),
            AudioCaptureMetricsSnapshot {
                dropped_chunks: 1,
                disconnected_chunks: 1,
            }
        );
    }

    #[test]
    fn metrics_are_shared_across_clones() {
        let metrics = AudioCaptureMetrics::default();
        let callback_metrics = metrics.clone();
        let (sender, receiver) = std::sync::mpsc::sync_channel(0);
        drop(receiver);

        callback_metrics.record_send(sender.try_send(AudioChunk {
            samples: vec![0.0],
            sample_rate: 48_000,
            channels: 1,
            timestamp_100ns: None,
        }));

        assert_eq!(metrics.snapshot().disconnected_chunks, 1);
    }
}

