use std::collections::HashSet;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::workers::{ChunkCoord, GenerationJob, WorkerPool};

/// Abstraction over the background worker pool so tests can inject a stub.
pub trait ChunkWorkers {
    fn try_submit(&self, job: GenerationJob) -> bool;
    fn drain_results(&self) -> Vec<crate::terrain::workers::GenerationResult>;
    fn retain_queued(
        &self,
        revision: u64,
        required: &HashSet<(i32, i32)>,
        center: ChunkCoord,
    ) -> Vec<GenerationJob>;
    fn queue_stats(&self) -> (usize, usize);
}

impl ChunkWorkers for WorkerPool {
    fn try_submit(&self, job: GenerationJob) -> bool {
        WorkerPool::try_submit(self, job)
    }

    fn drain_results(&self) -> Vec<crate::terrain::workers::GenerationResult> {
        WorkerPool::drain_results(self).collect()
    }

    fn retain_queued(
        &self,
        revision: u64,
        required: &HashSet<(i32, i32)>,
        center: ChunkCoord,
    ) -> Vec<GenerationJob> {
        WorkerPool::retain_queued(self, revision, required, center)
    }

    fn queue_stats(&self) -> (usize, usize) {
        WorkerPool::queue_stats(self)
    }
}

impl GiloChunkManager {
    pub(super) fn build_full_job(
        &self,
        key: &ChunkKey,
        dx: i64,
        dz: i64,
        revision: u64,
        settings: &TerrainSettings,
    ) -> GenerationJob {
        GenerationJob {
            seed: key.seed,
            coord: ChunkCoord {
                x: key.coord.x,
                z: key.coord.z,
            },
            settings: settings.clone(),
            chunk_config: self.active_chunk_config,
            revision,
            priority: (dx * dx + dz * dz) as u64,
            profile: self.profiling_enabled,
            pond_only: false,
        }
    }

    pub(super) fn build_pond_only_job(
        &self,
        key: &ChunkKey,
        dx: i64,
        dz: i64,
        revision: u64,
        settings: &TerrainSettings,
    ) -> GenerationJob {
        GenerationJob {
            seed: key.seed,
            coord: ChunkCoord {
                x: key.coord.x,
                z: key.coord.z,
            },
            settings: settings.clone(),
            chunk_config: self.active_chunk_config,
            revision,
            priority: (dx * dx + dz * dz) as u64,
            profile: self.profiling_enabled,
            pond_only: true,
        }
    }

    pub(super) fn submit_job(
        workers: &dyn ChunkWorkers,
        job: GenerationJob,
        key: ChunkKey,
        state: &mut StreamState,
    ) -> bool {
        if workers.try_submit(job) {
            state.mark_submitted(key);
            true
        } else {
            false
        }
    }
}
