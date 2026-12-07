use std::sync::mpsc::SyncSender;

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
}

/// Owns a live input stream. Dropping this value stops microphone capture.
pub struct AudioInputCapture {
    _stream: cpal::Stream,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioCaptureError {
    NoInputDevice,
    DeviceNotFound(String),
    Device(String),
    UnsupportedSampleFormat(String),
    Stream(String),
}

impl std::fmt::Display for AudioCaptureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoInputDevice => write!(formatter, "No hay un dispositivo de entrada disponible"),
            Self::DeviceNotFound(name) => write!(formatter, "No se encontró el dispositivo: {name}"),
            Self::Device(error) => write!(formatter, "Error al consultar el dispositivo: {error}"),
            Self::UnsupportedSampleFormat(format) => write!(formatter, "Formato de audio no compatible: {format}"),
            Self::Stream(error) => write!(formatter, "No se pudo iniciar la captura: {error}"),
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
        let error_callback = |error| {
            eprintln!("Audio input stream error: {error}");
        };

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let sender = sender.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[f32], _| {
                        let _ = sender.try_send(AudioChunk {
                            samples: data.to_vec(),
                            sample_rate,
                            channels,
                        });
                    },
                    error_callback,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let sender = sender.clone();
                device.build_input_stream(
                    &config,
                    move |data: &[i16], _| {
                        let samples = data.iter().map(|sample| *sample as f32 / 32768.0).collect();
                        let _ = sender.try_send(AudioChunk {
                            samples,
                            sample_rate,
                            channels,
                        });
                    },
                    error_callback,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                device.build_input_stream(
                    &config,
                    move |data: &[u16], _| {
                        let samples = data
                            .iter()
                            .map(|sample| (*sample as f32 - 32768.0) / 32768.0)
                            .collect();
                        let _ = sender.try_send(AudioChunk {
                            samples,
                            sample_rate,
                            channels,
                        });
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
        })
    }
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
