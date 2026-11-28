//! Audio output through `cpal`, and the handle the UI uses to talk to it.

use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use crossbeam_channel::{Receiver, Sender, bounded};

use crate::processor::{Command, EngineStatus, Processor};
use crate::track::Track;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("no audio output device found")]
    NoDevice,
    #[error("audio device error: {0}")]
    Device(#[from] cpal::Error),
    #[error("unsupported sample format: {0}")]
    UnsupportedFormat(SampleFormat),
}

/// Handle to the running audio engine. Dropping it stops the audio output.
pub struct Engine {
    commands: Sender<Command>,
    garbage: Receiver<Arc<Track>>,
    status: Arc<EngineStatus>,
    device_name: String,
    sample_rate: u32,
    // Must be kept alive for audio to keep flowing.
    _stream: cpal::Stream,
}

impl Engine {
    /// Opens the default output device and starts the audio stream.
    pub fn start() -> Result<Self, EngineError> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(EngineError::NoDevice)?;
        let device_name = device
            .description()
            .map(|d| d.name().to_owned())
            .unwrap_or_else(|_| "Unknown device".to_owned());

        let supported = device.default_output_config()?;
        let sample_format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let sample_rate = config.sample_rate;
        log::info!(
            "audio output: {device_name}, {sample_rate} Hz, {} ch, {sample_format:?}",
            config.channels
        );

        let (commands, command_rx) = bounded(1024);
        let (garbage_tx, garbage) = bounded(64);
        let status = Arc::new(EngineStatus::default());
        let processor = Processor::new(sample_rate, command_rx, garbage_tx, status.clone());

        let stream = match sample_format {
            SampleFormat::F32 => build_stream::<f32>(&device, config, processor)?,
            SampleFormat::F64 => build_stream::<f64>(&device, config, processor)?,
            SampleFormat::I16 => build_stream::<i16>(&device, config, processor)?,
            SampleFormat::I32 => build_stream::<i32>(&device, config, processor)?,
            SampleFormat::U16 => build_stream::<u16>(&device, config, processor)?,
            SampleFormat::U8 => build_stream::<u8>(&device, config, processor)?,
            other => return Err(EngineError::UnsupportedFormat(other)),
        };
        stream.play()?;

        Ok(Self {
            commands,
            garbage,
            status,
            device_name,
            sample_rate,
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

    /// Frees tracks the audio thread no longer uses. Call this regularly from
    /// the UI thread (e.g. once per frame).
    pub fn collect_garbage(&self) {
        for track in self.garbage.try_iter() {
            drop(track);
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
