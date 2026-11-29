//! Background jobs: reading tags and analysing tracks (BPM, key, gain)
//! without blocking the UI.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use ferrite_library::TagInfo;

pub enum Job {
    ReadTags(PathBuf),
    Analyze(PathBuf),
}

pub struct Analysis {
    pub bpm: Option<f64>,
    pub first_beat_secs: Option<f64>,
    pub key: Option<String>,
    pub gain_db: f32,
    pub duration_secs: f64,
}

pub enum JobResult {
    Tags(PathBuf, TagInfo),
    Analysis(PathBuf, Result<Analysis, String>),
}

pub struct Worker {
    jobs: Sender<Job>,
    results: Receiver<JobResult>,
    pending: usize,
}

impl Worker {
    /// Starts the worker threads (a couple, leaving cores for audio).
    pub fn start(ctx: &egui::Context) -> Self {
        let (jobs, job_rx) = channel::<Job>();
        let (result_tx, results) = channel();
        let job_rx = Arc::new(Mutex::new(job_rx));
        let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 3));
        for i in 0..threads {
            let job_rx = job_rx.clone();
            let result_tx = result_tx.clone();
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name(format!("ferrite-worker-{i}"))
                .spawn(move || {
                    loop {
                        let job = match job_rx.lock() {
                            Ok(rx) => rx.recv(),
                            Err(_) => return,
                        };
                        let Ok(job) = job else { return };
                        let result = match job {
                            Job::ReadTags(path) => {
                                let tags = ferrite_library::read_tags(&path);
                                JobResult::Tags(path, tags)
                            }
                            Job::Analyze(path) => {
                                let analysis = analyze(&path);
                                JobResult::Analysis(path, analysis)
                            }
                        };
                        if result_tx.send(result).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                })
                .expect("spawning a worker thread");
        }
        Self {
            jobs,
            results,
            pending: 0,
        }
    }

    pub fn submit(&mut self, job: Job) {
        if self.jobs.send(job).is_ok() {
            self.pending += 1;
        }
    }

    /// Jobs submitted and not finished yet.
    pub fn pending(&self) -> usize {
        self.pending
    }

    pub fn poll(&mut self) -> Vec<JobResult> {
        let results: Vec<JobResult> = self.results.try_iter().collect();
        self.pending = self.pending.saturating_sub(results.len());
        results
    }
}

fn analyze(path: &std::path::Path) -> Result<Analysis, String> {
    let track = ferrite_core::load_track(path).map_err(|e| e.to_string())?;
    let grid = track.beat_grid();
    Ok(Analysis {
        bpm: grid.map(|g| g.bpm),
        first_beat_secs: grid.map(|g| g.first_beat_secs),
        key: track.key.map(|k| k.name()),
        gain_db: track.gain_db,
        duration_secs: track.duration_secs(),
    })
}
