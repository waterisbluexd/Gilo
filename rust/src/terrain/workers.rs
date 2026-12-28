use std::{
    collections::HashSet,
    sync::{Arc, Condvar, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::Instant,
};

use super::{
    generator::{self, ChunkConfig, TerrainSettings},
    mesh::{self, MeshData},
    noise::ValueNoise2,
    water::pond_mesh::{self, PondMeshData},
};
use crate::terrain::generator::TreeInstance;

pub(crate) const MAX_QUEUED_JOBS: usize = 96;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ChunkCoord {
    pub x: i32,
    pub z: i32,
}

#[derive(Clone)]
pub struct GenerationJob {
    pub seed: u32,
    pub coord: ChunkCoord,
    pub settings: TerrainSettings,
    pub chunk_config: ChunkConfig,
    pub revision: u64,
    pub priority: u64,
    pub profile: bool,
    pub pond_only: bool,
    /// Cached tree list for this (seed, coord), reused across LOD changes.
    pub cached_trees: Option<Arc<Vec<TreeInstance>>>,
}

pub struct GenerationResult {
    pub seed: u32,
    pub coord: ChunkCoord,
    pub revision: u64,
    #[allow(dead_code)]
    pub generation_micros: u128,
    #[allow(dead_code)]
    pub mesh_data_micros: u128,
    #[allow(dead_code)]
    pub pond_micros: u128,
    #[allow(dead_code)]
    pub profiled: bool,
    pub pond_only: bool,
    pub resolution: usize,
    pub mesh: Option<Arc<MeshData>>,
    pub pond_mesh_data: Option<PondMeshData>,
    /// Full shadow-trees list (with margin) from generate_trees(), for caching.
    /// Only Some when trees were freshly generated (not from cache).
    pub shadow_trees: Option<Arc<Vec<TreeInstance>>>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct JobIdentity {
    seed: u32,
    coord: ChunkCoord,
    revision: u64,
}

impl From<&GenerationJob> for JobIdentity {
    fn from(job: &GenerationJob) -> Self {
        Self {
            seed: job.seed,
            coord: job.coord,
            revision: job.revision,
        }
    }
}

fn reserve_job_identity(active_jobs: &mut HashSet<JobIdentity>, job: &GenerationJob) -> bool {
    active_jobs.insert(JobIdentity::from(job))
}

fn run_job_and_release<T>(
    queue: &SharedQueue,
    identity: JobIdentity,
    operation: impl FnOnce() -> T,
) -> Option<T> {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(operation));
    queue
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .active_jobs
        .remove(&identity);
    result.ok()
}

struct QueueState {
    jobs: Vec<GenerationJob>,
    active_jobs: HashSet<JobIdentity>,
    shutdown: bool,
}

struct SharedQueue {
    state: Mutex<QueueState>,
    available: Condvar,
}

pub struct WorkerPool {
    queue: Arc<SharedQueue>,
    results: mpsc::Receiver<GenerationResult>,
    handles: Vec<JoinHandle<()>>,
}

/// Resolve the number of worker threads to use.
///
/// - `requested <= 0`: auto mode, returns `max(2, available / 2)`.
/// - `requested > 0`: returns `requested.clamp(1, 16)`, then capped at `available`
///   (never more threads than logical CPUs).
pub fn resolve_worker_count(requested: i64, available: usize) -> usize {
    if requested <= 0 {
        (2usize).max(available / 2).min(available)
    } else {
        (requested.clamp(1, 16) as usize).min(available)
    }
}

impl WorkerPool {
    pub fn new(worker_count: usize) -> Self {
        let queue = Arc::new(SharedQueue {
            state: Mutex::new(QueueState {
                jobs: Vec::new(),
                active_jobs: HashSet::new(),
                shutdown: false,
            }),
            available: Condvar::new(),
        });
        let (result_sender, results) = mpsc::channel();
        let mut handles = Vec::with_capacity(worker_count);

        for worker_index in 0..worker_count {
            let queue = Arc::clone(&queue);
            let result_sender = result_sender.clone();
            handles.push(
                thread::Builder::new()
                    .name(format!("gilo-worker-{worker_index}"))
                    .spawn(move || worker_loop(queue, result_sender))
                    .expect("failed to create terrain worker"),
            );
        }

        Self {
            queue,
            results,
            handles,
        }
    }

    pub fn try_submit(&self, job: GenerationJob) -> bool {
        let mut state = self
            .queue
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.shutdown || state.jobs.len() >= MAX_QUEUED_JOBS {
            return false;
        }
        if !reserve_job_identity(&mut state.active_jobs, &job) {
            return false;
        }
        state.jobs.push(job);
        self.queue.available.notify_one();
        true
    }

    pub fn retain_queued(
        &self,
        revision: u64,
        required: &HashSet<(i32, i32)>,
        center: ChunkCoord,
    ) -> Vec<GenerationJob> {
        let mut state = self
            .queue
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut retained = Vec::with_capacity(state.jobs.len());
        let mut discarded = Vec::new();
        let mut discarded_identities = Vec::new();
        for mut job in state.jobs.drain(..) {
            if job.revision == revision && required.contains(&(job.coord.x, job.coord.z)) {
                job.priority = priority_from_center(job.coord, center);
                retained.push(job);
            } else {
                discarded_identities.push(JobIdentity::from(&job));
                discarded.push(job);
            }
        }
        state.jobs = retained;
        for identity in discarded_identities {
            state.active_jobs.remove(&identity);
        }
        discarded
    }

    pub fn drain_results(&self) -> impl Iterator<Item = GenerationResult> + '_ {
        self.results.try_iter()
    }

    pub fn queue_stats(&self) -> (usize, usize) {
        let state = self
            .queue
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (
            state.jobs.len(),
            state.active_jobs.len().saturating_sub(state.jobs.len()),
        )
    }
}

fn priority_from_center(coord: ChunkCoord, center: ChunkCoord) -> u64 {
    let dx = coord.x as i64 - center.x as i64;
    let dz = coord.z as i64 - center.z as i64;
    (dx * dx + dz * dz) as u64
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        {
            let mut state = self
                .queue
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.shutdown = true;
            state.jobs.clear();
        }
        self.queue.available.notify_all();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn worker_loop(queue: Arc<SharedQueue>, results: mpsc::Sender<GenerationResult>) {
    loop {
        let job = {
            let mut state = queue
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            while state.jobs.is_empty() && !state.shutdown {
                state = queue
                    .available
                    .wait(state)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            if state.shutdown {
                return;
            }
            let next_index = state
                .jobs
                .iter()
                .enumerate()
                .min_by_key(|(_, job)| job.priority)
                .map(|(index, _)| index)
                .expect("non-empty worker queue");
            state.jobs.swap_remove(next_index)
        };

        let identity = JobIdentity::from(&job);
        let generated = run_job_and_release(&queue, identity, || {
            if job.pond_only {
                // Pond-only job: skip terrain generation, compute only pond mesh data.
                let pond_started = job.profile.then(Instant::now);
                let noise = ValueNoise2::new(job.seed);
                let pond_data = pond_mesh::build_pond_mesh_data(
                    job.coord.x,
                    job.coord.z,
                    job.chunk_config.size as f32,
                    job.chunk_config.resolution,
                    4.0,
                    &noise,
                    &job.settings.water,
                    &|_, _| job.settings.water.water_level as f32,
                );
                let pond_micros = pond_started
                    .map(|started| started.elapsed().as_micros())
                    .unwrap_or_default();
                (0, 0, pond_micros, None, Some(pond_data), None)
            } else {
                let data = generator::generate_with_config(
                    job.seed,
                    job.coord.x,
                    job.coord.z,
                    &job.settings,
                    job.chunk_config,
                    job.profile,
                    job.cached_trees.as_ref(),
                );
                let mesh_started = job.profile.then(Instant::now);
                let mut mesh = mesh::build_mesh_data(&data, job.chunk_config.skirt_depth);
                let mesh_data_micros = mesh_started
                    .map(|started| started.elapsed().as_micros())
                    .unwrap_or_default();
                mesh.mesh_packing_micros = mesh_data_micros;
                let mesh = Arc::new(mesh);
                // Return freshly generated shadow trees for caching (None when
                // trees came from cache, since they're already cached).
                let _shadow_trees = if job.cached_trees.is_some() {
                    None
                } else {
                    Some(data.shadow_trees.clone())
                };
                let pond_started = job.profile.then(Instant::now);
                let noise = ValueNoise2::new(job.seed);
                let pond_data = pond_mesh::build_pond_mesh_data(
                    job.coord.x,
                    job.coord.z,
                    job.chunk_config.size as f32,
                    job.chunk_config.resolution,
                    4.0,
                    &noise,
                    &job.settings.water,
                    &|world_x, world_z| {
                        let half = data.size as f64 * 0.5;
                        let spacing = data.size as f64 / data.resolution as f64;
                        let col = ((world_x + half) / spacing).round() as i64;
                        let row = ((world_z + half) / spacing).round() as i64;
                        let col = col.clamp(0, data.resolution as i64 - 1);
                        let row = row.clamp(0, data.resolution as i64 - 1);
                        data.heights[(row as usize) * (data.resolution + 1) + (col as usize)]
                    },
                );
                let pond_micros = pond_started
                    .map(|started| started.elapsed().as_micros())
                    .unwrap_or_default();
                (
                    data.generation_micros,
                    mesh_data_micros,
                    pond_micros,
                    Some(mesh),
                    Some(pond_data),
                    _shadow_trees,
                )
            }
        });
        let (generation_micros, mesh_data_micros, pond_micros, mesh, pond_mesh_data, shadow_trees) =
            match generated {
                Some((
                    generation_micros,
                    mesh_data_micros,
                    pond_micros,
                    mesh,
                    pond_mesh_data,
                    shadow_trees,
                )) => (
                    generation_micros,
                    mesh_data_micros,
                    pond_micros,
                    mesh,
                    pond_mesh_data,
                    shadow_trees,
                ),
                None => (0, 0, 0, None, None, None),
            };
        if results
            .send(GenerationResult {
                seed: job.seed,
                coord: job.coord,
                revision: job.revision,
                generation_micros,
                mesh_data_micros,
                pond_micros,
                profiled: job.profile,
                pond_only: job.pond_only,
                resolution: job.chunk_config.resolution,
                mesh,
                pond_mesh_data,
                shadow_trees,
            })
            .is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::{
        ChunkCoord, GenerationJob, JobIdentity, QueueState, SharedQueue, WorkerPool,
        priority_from_center, reserve_job_identity, run_job_and_release,
    };
    use crate::terrain::generator::{ChunkConfig, TerrainSettings};
    use std::sync::{Condvar, Mutex};

    fn job(revision: u64) -> GenerationJob {
        GenerationJob {
            seed: 7,
            coord: super::ChunkCoord { x: -3, z: 4 },
            settings: TerrainSettings::default(),
            chunk_config: ChunkConfig::default(),
            revision,
            priority: 0,
            profile: false,
            pond_only: false,
            cached_trees: None,
        }
    }

    #[test]
    fn queued_or_running_chunk_identity_cannot_be_submitted_twice() {
        let mut active_jobs = HashSet::new();
        assert!(reserve_job_identity(&mut active_jobs, &job(11)));
        assert!(!reserve_job_identity(&mut active_jobs, &job(11)));
        assert!(reserve_job_identity(&mut active_jobs, &job(12)));
    }

    #[test]
    fn queued_priority_is_measured_from_the_current_center() {
        assert_eq!(
            priority_from_center(ChunkCoord { x: 8, z: 2 }, ChunkCoord { x: 5, z: 6 }),
            25
        );
        assert_eq!(
            priority_from_center(ChunkCoord { x: 5, z: 6 }, ChunkCoord { x: 5, z: 6 }),
            0
        );
    }

    #[test]
    fn panicking_job_releases_its_active_identity() {
        let job = job(11);
        let identity = JobIdentity::from(&job);
        let queue = SharedQueue {
            state: Mutex::new(QueueState {
                jobs: Vec::new(),
                active_jobs: HashSet::from([identity]),
                shutdown: false,
            }),
            available: Condvar::new(),
        };

        assert!(run_job_and_release(&queue, identity, || panic!("test worker panic")).is_none());
        assert!(!queue.state.lock().unwrap().active_jobs.contains(&identity));
    }

    #[test]
    fn resolve_worker_count_auto_on_16_returns_8() {
        assert_eq!(super::resolve_worker_count(0, 16), 8);
    }

    #[test]
    fn resolve_worker_count_auto_on_1_returns_2_capped_to_available() {
        assert_eq!(super::resolve_worker_count(0, 1), 1);
    }

    #[test]
    fn resolve_worker_count_explicit_8_on_16_returns_8() {
        assert_eq!(super::resolve_worker_count(8, 16), 8);
    }

    #[test]
    fn resolve_worker_count_explicit_8_on_4_returns_4() {
        assert_eq!(super::resolve_worker_count(8, 4), 4);
    }

    #[test]
    fn resolve_worker_count_explicit_99_on_32_returns_16() {
        assert_eq!(super::resolve_worker_count(99, 32), 16);
    }

    #[test]
    fn resolve_worker_count_negative_returns_auto() {
        assert_eq!(super::resolve_worker_count(-1, 16), 8);
    }

    /// Benchmark: compare generation throughput across different worker counts.
    /// Submits the same set of jobs to pools of different sizes and measures
    /// total completion time. Ignored by default; run with
    /// `cargo test --release -- --ignored benchmark_worker_count --nocapture`.
    #[test]
    #[ignore]
    fn benchmark_worker_count() {
        use std::time::Instant;

        let worker_counts: [usize; 4] = [1, 2, 4, 8];
        let seed: u32 = 42;
        let revision: u64 = 1;
        let config = ChunkConfig::default();
        let settings = TerrainSettings::default();
        let n_jobs = 20;

        eprintln!("=== Worker Count Benchmark ===");
        eprintln!("Jobs: {}", n_jobs);
        eprintln!("Resolution: {}, Size: {}", config.resolution, config.size);
        eprintln!();

        let mut results: Vec<(usize, f64)> = Vec::new();

        for &worker_count in &worker_counts {
            let pool = WorkerPool::new(worker_count);

            // Submit all jobs
            let mut submitted = 0;
            for i in 0..n_jobs {
                let cx = (i / 5) as i32 - 2;
                let cz = (i % 5) as i32 - 2;
                let job = GenerationJob {
                    seed,
                    coord: ChunkCoord { x: cx, z: cz },
                    settings: settings.clone(),
                    chunk_config: config,
                    revision,
                    priority: 0,
                    profile: false,
                    pond_only: false,
                    cached_trees: None,
                };
                if pool.try_submit(job) {
                    submitted += 1;
                }
            }

            // Drain all results
            let started = Instant::now();
            let mut drained = 0;
            while drained < submitted {
                for _ in pool.drain_results() {
                    drained += 1;
                }
                if drained < submitted {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            let elapsed = started.elapsed();

            let ms_per_chunk = elapsed.as_micros() as f64 / submitted as f64 / 1000.0;
            results.push((worker_count, ms_per_chunk));

            eprintln!(
                "Workers: {:>2}  Submitted: {:>3}  Drained: {:>3}  Total: {:>6} ms  Per chunk: {:.3} ms",
                worker_count,
                submitted,
                drained,
                elapsed.as_millis(),
                ms_per_chunk
            );
        }

        eprintln!();
        eprintln!("Summary (ms per chunk):");
        for (wc, mpc) in &results {
            eprintln!("  {} workers: {:.3} ms", wc, mpc);
        }
    }
}
