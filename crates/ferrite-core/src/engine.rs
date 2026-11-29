//! Audio output through `cpal`, and the handle the UI uses to talk to it.

use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig};
use crossbeam_channel::{Receiver, Sender, bounded};

use crate::mixer::OutputMode;
use crate::processor::{Command, EngineStatus, Garbage, Processor};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("no audio output device found")]
    NoDevice,
    #[error("audio device error: {0}")]
    Device(#[from] cpal::Error),
    #[error("unsupported sample format: {0}")]
    UnsupportedFormat(SampleFormat),
}

/// What the engine should open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioConfig {
    /// Output device name; `None` (or an unknown name) uses the default.
    pub device: Option<String>,
    pub output_mode: OutputMode,
    /// Buffer size in frames; `None` lets the driver choose.
    pub buffer_frames: Option<u32>,
}

/// An output device, as listed for the settings window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub name: String,
    pub max_channels: u16,
    pub is_default: bool,
}

/// Handle to the running audio engine. Dropping it stops the audio output.
pub struct Engine {
    commands: Sender<Command>,
    garbage: Receiver<Garbage>,
    status: Arc<EngineStatus>,
    device_name: String,
    sample_rate: u32,
    channels: u16,
    output_mode: OutputMode,
    buffer_frames: Option<u32>,
    // Must be kept alive for audio to keep flowing.
    _stream: cpal::Stream,
}

fn device_name(device: &cpal::Device) -> String {
    device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| "Unknown device".to_owned())
}

impl Engine {
    /// Lists the output devices of the default audio host.
    pub fn output_devices() -> Vec<DeviceInfo> {
        let host = cpal::default_host();
        let default = host.default_output_device().map(|d| device_name(&d));
        let Ok(devices) = host.output_devices() else {
            return Vec::new();
        };
        devices
            .map(|device| {
                let name = device_name(&device);
                let max_channels = device
                    .supported_output_configs()
                    .map(|configs| configs.map(|c| c.channels()).max().unwrap_or(2))
                    .unwrap_or(2);
                DeviceInfo {
                    is_default: default.as_deref() == Some(name.as_str()),
                    name,
                    max_channels,
                }
            })
            .collect()
    }

    /// Opens the default output device with default settings.
    pub fn start_default() -> Result<Self, EngineError> {
        Self::start(&AudioConfig::default())
    }

    /// Opens the configured output device and starts the audio stream.
    ///
    /// If the device has fewer channels than the output mode needs, the
    /// engine falls back to [`OutputMode::MasterOnly`]
    /// (see [`Engine::output_mode`]).
    pub fn start(config: &AudioConfig) -> Result<Self, EngineError> {
        let host = cpal::default_host();
        let device = config
            .device
            .as_deref()
            .and_then(|wanted| {
                host.output_devices()
                    .ok()?
                    .find(|d| device_name(d) == wanted)
            })
            .or_else(|| host.default_output_device())
            .ok_or(EngineError::NoDevice)?;
        let device_name = device_name(&device);

        let default = device.default_output_config()?;
        let mut output_mode = config.output_mode;
        let wanted_channels = output_mode.channels();
        let supported = if default.channels() >= wanted_channels {
            default
        } else {
            // Look for a configuration with enough channels at the same rate.
            let rate = default.sample_rate();
            let found = device
                .supported_output_configs()
                .ok()
                .and_then(|mut configs| {
                    configs.find(|c| {
                        c.channels() >= wanted_channels
                            && c.min_sample_rate() <= rate
                            && rate <= c.max_sample_rate()
                    })
                });
            match found {
                Some(range) => range.with_sample_rate(rate),
                None => {
                    log::warn!(
                        "{device_name} has no {wanted_channels}-channel output; using master only"
                    );
                    output_mode = OutputMode::MasterOnly;
                    default
                }
            }
        };

        let sample_format = supported.sample_format();
        let mut stream_config: StreamConfig = supported.into();
        if let Some(frames) = config.buffer_frames {
            stream_config.buffer_size = BufferSize::Fixed(frames);
        }
        let sample_rate = stream_config.sample_rate;
        let channels = stream_config.channels;
        log::info!(
            "audio output: {device_name}, {sample_rate} Hz, {channels} ch, {sample_format:?}, \
             buffer {:?}, {output_mode:?}",
            stream_config.buffer_size
        );

        let (commands, command_rx) = bounded(1024);
        let (garbage_tx, garbage) = bounded(256);
        let status = Arc::new(EngineStatus::default());
        let processor = Processor::new(sample_rate, command_rx, garbage_tx, status.clone());
        commands
            .try_send(Command::SetOutputMode(output_mode))
            .expect("fresh queue has room");

        let stream = match sample_format {
            SampleFormat::F32 => build_stream::<f32>(&device, stream_config, processor),
            SampleFormat::F64 => build_stream::<f64>(&device, stream_config, processor),
            SampleFormat::I16 => build_stream::<i16>(&device, stream_config, processor),
            SampleFormat::I32 => build_stream::<i32>(&device, stream_config, processor),
            SampleFormat::U16 => build_stream::<u16>(&device, stream_config, processor),
            SampleFormat::U8 => build_stream::<u8>(&device, stream_config, processor),
            other => return Err(EngineError::UnsupportedFormat(other)),
        }?;
        stream.play()?;

        Ok(Self {
            commands,
            garbage,
            status,
            device_name,
            sample_rate,
            channels,
            output_mode,
            buffer_frames: config.buffer_frames,
            _stream: stream,
        })
    }

    /// Sends a command to the audio thread. Never blocks; if the queue is
    /// full the command is dropped (and logged).
    pub fn send(&self, command: Command) {
        if let Err(err) = self.commands.try_send(command) {
            log::warn!("audio command dropped: {err}");
        }
    }

    /// Live state published by the audio thread.
    pub fn status(&self) -> &EngineStatus {
        &self.status
    }

    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    /// Output mode actually in use (may differ from the requested one if the
    /// device lacks channels).
    pub fn output_mode(&self) -> OutputMode {
        self.output_mode
    }

    pub fn buffer_frames(&self) -> Option<u32> {
        self.buffer_frames
    }

    /// Frees what the audio thread no longer uses. Call this regularly from
    /// the UI thread (e.g. once per frame).
    pub fn collect_garbage(&self) {
        for item in self.garbage.try_iter() {
            drop(item);
        }
    }
}

fn build_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    mut processor: Processor,
) -> Result<cpal::Stream, EngineError>
where
    T: SizedSample + FromSample<f32> + Send + 'static,
{
    let channels = usize::from(config.channels);
    // Conversion buffer for non-f32 devices, reused across callbacks.
    let mut buffer: Vec<f32> = vec![0.0; 16_384];

    let stream = device.build_output_stream::<T, _, _>(
        config,
        move |data: &mut [T], _| {
            if buffer.len() < data.len() {
                buffer.resize(data.len(), 0.0);
            }
            let buf = &mut buffer[..data.len()];
            processor.process(buf, channels);
            for (dst, &src) in data.iter_mut().zip(buf.iter()) {
                *dst = T::from_sample(src);
            }
        },
        |err| log::error!("audio stream error: {err}"),
        None,
    )?;
    Ok(stream)
}
