//! Bounded background decode pool — zero decoding on the UI thread.
//!
//! Jobs live in a shared priority deque guarded by a mutex + condvar:
//! preview / hover hi-res work is pushed to the front, grid thumbnails are
//! appended to the back. Every job carries a filter/preview `generation`;
//! when the user changes filter or navigates the preview, the generation is
//! bumped and stale jobs are dropped before decoding (and never write cache
//! files after becoming stale).

use eframe::egui::Context;
use omarchy_walls_core::cache;
use omarchy_walls_core::decode as core_decode;
use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Tier {
    Thumb,
    Hi,
    Full,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DecodeKey {
    pub tier: Tier,
    pub path: String,
    pub width: u32,
}

pub struct DecodeJob {
    pub key: DecodeKey,
    pub gen: u64,
    pub thumb_path: PathBuf,
    pub thumb_width: u32,
    pub policy: String,
    pub hi_enabled: bool,
}

pub struct DecodeOutcome {
    pub key: DecodeKey,
    pub data: Result<(Vec<u8>, u32, u32), String>,
}

struct QueueState {
    jobs: VecDeque<DecodeJob>,
    shutdown: bool,
}

pub struct DecodePool {
    queue: Arc<(Mutex<QueueState>, Condvar)>,
    result_rx: Receiver<DecodeOutcome>,
    pending: HashSet<DecodeKey>,
    generation: Arc<AtomicU64>,
}

impl DecodePool {
    pub fn new(ctx: Context, workers: usize) -> Self {
        let (res_tx, res_rx) = channel::<DecodeOutcome>();
        let queue = Arc::new((
            Mutex::new(QueueState {
                jobs: VecDeque::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let generation = Arc::new(AtomicU64::new(1));
        let workers = workers.clamp(1, 8);
        for i in 0..workers {
            let queue = queue.clone();
            let tx = res_tx.clone();
            let gen = generation.clone();
            let ctx = ctx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("walls-decode-{i}"))
                .spawn(move || loop {
                    let job = {
                        let (lock, cv) = &*queue;
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(_) => break,
                        };
                        loop {
                            if guard.shutdown {
                                return;
                            }
                            if let Some(job) = guard.jobs.pop_front() {
                                break job;
                            }
                            guard = match cv.wait(guard) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                    };
                    if job.gen != gen.load(Ordering::SeqCst) {
                        continue;
                    }
                    let data = run_job(&job, &gen);
                    if job.gen != gen.load(Ordering::SeqCst) {
                        // Stale result: don't even upload a texture.
                        continue;
                    }
                    let _ = tx.send(DecodeOutcome {
                        key: job.key,
                        data,
                    });
                    ctx.request_repaint();
                });
        }
        Self {
            queue,
            result_rx: res_rx,
            pending: HashSet::new(),
            generation,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Invalidate all in-flight work (filter change, preview open/nav/close).
    /// Also purges stale queued jobs so rapid preview navigation can never
    /// flood the queue with work that is already obsolete.
    pub fn bump_generation(&mut self) -> u64 {
        let g = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.pending.clear();
        let (lock, _cv) = &*self.queue;
        if let Ok(mut guard) = lock.lock() {
            guard.jobs.retain(|j| j.gen == g);
        }
        g
    }

    pub fn pending_total(&self) -> usize {
        self.pending.len()
    }

    pub fn is_pending(&self, key: &DecodeKey) -> bool {
        self.pending.contains(key)
    }

    pub fn pending_thumbs(&self) -> usize {
        self.pending
            .iter()
            .filter(|k| k.tier == Tier::Thumb)
            .count()
    }

    /// Queue a decode job. `urgent` jobs (preview / hover hi-res) jump ahead
    /// of grid thumbnails.
    pub fn request(&mut self, job: DecodeJob, urgent: bool) -> bool {
        let key = job.key.clone();
        if !self.pending.insert(key.clone()) {
            return false;
        }
        {
            let (lock, cv) = &*self.queue;
            let Ok(mut guard) = lock.lock() else {
                self.pending.remove(&key);
                return false;
            };
            if guard.shutdown {
                self.pending.remove(&key);
                return false;
            }
            if urgent {
                guard.jobs.push_front(job);
            } else {
                guard.jobs.push_back(job);
            }
            cv.notify_one();
        }
        true
    }

    pub fn try_recv(&self) -> Option<DecodeOutcome> {
        self.result_rx.try_recv().ok()
    }

    pub fn accept(&mut self, key: &DecodeKey) -> bool {
        self.pending.remove(key)
    }
}

impl Drop for DecodePool {
    fn drop(&mut self) {
        let (lock, cv) = &*self.queue;
        if let Ok(mut guard) = lock.lock() {
            guard.shutdown = true;
            cv.notify_all();
        }
    }
}

fn is_current(job: &DecodeJob, gen: &Arc<AtomicU64>) -> bool {
    job.gen == gen.load(Ordering::SeqCst)
}

fn run_job(job: &DecodeJob, gen: &Arc<AtomicU64>) -> Result<(Vec<u8>, u32, u32), String> {
    let src = std::path::Path::new(&job.key.path);
    let rgba = match job.key.tier {
        Tier::Thumb => {
            let img = if job.thumb_path.is_file() {
                match core_decode::decode_scaled(&job.thumb_path, job.key.width) {
                    Ok(i) => i,
                    Err(_) => core_decode::decode_scaled(src, job.thumb_width)
                        .map_err(|e| e.to_string())?,
                }
            } else {
                let full = core_decode::decode_scaled(src, job.thumb_width)
                    .map_err(|e| e.to_string())?;
                if job.policy != "off" && is_current(job, gen) {
                    if let Ok(bytes) = core_decode::encode_jpeg(&full, 82) {
                        let _ = cache::atomic_write(&job.thumb_path, &bytes);
                    }
                }
                full
            };
            let img = core_decode::fit_width(img, job.key.width);
            img.to_rgba8()
        }
        Tier::Hi => {
            if job.hi_enabled {
                let hp = cache::hi_path(&job.key.path, job.key.width);
                let img = if hp.is_file() {
                    match core_decode::decode_scaled(&hp, job.key.width) {
                        Ok(i) => i,
                        Err(_) => core_decode::decode_scaled(src, job.key.width)
                            .map_err(|e| e.to_string())?,
                    }
                } else {
                    let full = core_decode::decode_scaled(src, job.key.width)
                        .map_err(|e| e.to_string())?;
                    if is_current(job, gen) {
                        if let Ok(bytes) = core_decode::encode_jpeg(&full, 88) {
                            let _ = cache::atomic_write(&hp, &bytes);
                        }
                    }
                    full
                };
                img.to_rgba8()
            } else {
                let img = core_decode::decode_scaled(src, job.key.width)
                    .map_err(|e| e.to_string())?;
                img.to_rgba8()
            }
        }
        Tier::Full => {
            let img = core_decode::decode_scaled(src, job.key.width)
                .map_err(|e| e.to_string())?;
            img.to_rgba8()
        }
    };
    let (w, h) = (rgba.width(), rgba.height());
    Ok((rgba.into_raw(), w, h))
}
