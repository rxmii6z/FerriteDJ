//! Recording the master output to a WAV file.
//!
//! The audio thread pushes samples into a lock-free ring buffer
//! ([`RecordSink`]); a writer thread drains it to disk. Dropping the sink
//! (which happens when the recording is stopped) ends the writer thread.

use std::fmt;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

/// Seconds of audio the ring buffer can hold if the disk stalls.
const BUFFER_SECS: usize = 8;

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("could not write the recording: {0}")]
    Wav(#[from] hound::Error),
    #[error("the recording thread stopped unexpectedly")]
    Thread,
}

/// Audio-thread end of a recording.
pub struct RecordSink {
    producer: Producer<f32>,
    dropped: u64,
}

impl fmt::Debug for RecordSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RecordSink")
            .field("free", &self.producer.slots())
            .field("dropped", &self.dropped)
            .finish()
    }
}

impl RecordSink {
    /// Queues interleaved stereo samples. Never blocks: if the writer can't
    /// keep up the samples are dropped (and counted).
    pub fn push(&mut self, stereo: &[f32]) {
        let n = stereo.len().min(self.producer.slots()) & !1;
        if let Ok(mut chunk) = self.producer.write_chunk_uninit(n) {
            let (a, b) = chunk.as_mut_slices();
            let (first, second) = stereo[..n].split_at(a.len());
            for (dst, &src) in a.iter_mut().zip(first) {
                dst.write(src);
            }
            for (dst, &src) in b.iter_mut().zip(second) {
                dst.write(src);
            }
            // SAFETY: every slot of the chunk was written above.
            unsafe { chunk.commit_all() };
        }
        self.dropped += (stereo.len() - n) as u64;
    }

    /// Samples dropped because the disk was too slow.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }
}

/// UI-side handle of a recording in progress.
pub struct Recorder {
    path: PathBuf,
    sample_rate: u32,
    thread: Option<JoinHandle<Result<u64, RecordError>>>,
}

impl fmt::Debug for Recorder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorder")
            .field("path", &self.path)
            .finish()
    }
}

impl Recorder {
    /// Creates the WAV file (stereo, 24-bit) and starts the writer thread.
    /// Hand the returned sink to the audio thread.
    pub fn start(path: &Path, sample_rate: u32) -> Result<(Self, RecordSink), RecordError> {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate,
            bits_per_sample: 24,
            sample_format: hound::SampleFormat::Int,
        };
        let writer = hound::WavWriter::create(path, spec)?;
        let (producer, consumer) = RingBuffer::new(sample_rate as usize * 2 * BUFFER_SECS);
        let thread = std::thread::Builder::new()
            .name("ferrite-recorder".into())
            .spawn(move || write_loop(writer, consumer))
            .map_err(|_| RecordError::Thread)?;
        Ok((
            Self {
                path: path.to_owned(),
                sample_rate,
                thread: Some(thread),
            },
            RecordSink {
                producer,
                dropped: 0,
            },
        ))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Whether the writer thread has finished (the sink was dropped and
    /// everything is on disk).
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Waits for the writer thread and returns the number of frames written.
    /// Only blocks if the sink is still alive somewhere.
    pub fn finish(mut self) -> Result<u64, RecordError> {
        match self.thread.take() {
            Some(thread) => thread.join().map_err(|_| RecordError::Thread)?,
            None => Ok(0),
        }
    }
}

fn write_loop(
    mut writer: hound::WavWriter<std::io::BufWriter<std::fs::File>>,
    mut consumer: Consumer<f32>,
) -> Result<u64, RecordError> {
    const SCALE: f32 = 8_388_607.0; // 2^23 - 1
    let mut samples = 0_u64;
    loop {
        let available = consumer.slots();
        if available == 0 {
            if consumer.is_abandoned() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }
        let chunk = consumer
            .read_chunk(available)
            .expect("slots() reported these samples");
        let (a, b) = chunk.as_slices();
        for &s in a.iter().chain(b) {
            writer.write_sample((s.clamp(-1.0, 1.0) * SCALE) as i32)?;
        }
        samples += available as u64;
        chunk.commit_all();
    }
    writer.finalize()?;
    Ok(samples / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_a_wav_file() {
        let dir = std::env::temp_dir().join(format!("ferrite-rec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("take.wav");

        let (recorder, mut sink) = Recorder::start(&path, 8_000).unwrap();
        let block: Vec<f32> = (0..200)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        for _ in 0..40 {
            sink.push(&block);
        }
        assert_eq!(sink.dropped(), 0);
        drop(sink);
        assert_eq!(recorder.finish().unwrap(), 4_000);

        let mut reader = hound::WavReader::open(&path).unwrap();
        assert_eq!(reader.spec().bits_per_sample, 24);
        assert_eq!(reader.duration(), 4_000);
        let first: Vec<i32> = reader
            .samples::<i32>()
            .take(2)
            .map(Result::unwrap)
            .collect();
        assert!((first[0] as f32 / 8_388_607.0 - 0.5).abs() < 1e-4);
        assert!((first[1] as f32 / 8_388_607.0 + 0.5).abs() < 1e-4);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn full_buffer_drops_instead_of_blocking() {
        let (producer, _consumer) = RingBuffer::new(10);
        let mut sink = RecordSink {
            producer,
            dropped: 0,
        };
        sink.push(&[0.0; 16]);
        assert_eq!(sink.dropped(), 6);
    }
}
