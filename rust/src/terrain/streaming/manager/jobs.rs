use std::collections::HashSet;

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
