use std::collections::HashSet;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::streaming::cache::{ChunkCoordKey, ChunkKey, TreeCache, TreeCacheKey};
use crate::terrain::streaming::manager::jobs::ChunkWorkers;
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::workers::GenerationJob;

/// Context for planning and submitting chunk generation jobs.
#[allow(dead_code)]
#[allow(clippy::type_complexity)]
pub struct ScheduleContext<'a> {
    pub state: &'a mut StreamState,
    pub cache: &'a mut crate::terrain::streaming::cache::MeshCache,
    pub tree_cache: &'a mut TreeCache,
    pub tree_cache_capacity: usize,
    pub loaded: &'a dyn Fn(&ChunkKey) -> bool,
    pub required: &'a HashSet<ChunkKey>,
    pub camera_chunk: (i32, i32),
    pub workers: &'a dyn ChunkWorkers,
    pub settings: &'a TerrainSettings,
    pub revision: u64,
    pub job_factory: &'a dyn Fn(&ChunkKey, i64, i64, u64, &TerrainSettings, bool) -> GenerationJob,
}

/// Summary of a scheduling pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct SubmitSummary {
    pub submitted_count: usize,
    pub uploads_queued: usize,
    pub queue_full: bool,
}

/// Plan and submit jobs for needed chunks.
///
/// Returns a `SubmitSummary` describing what happened.
#[allow(dead_code)]
pub fn plan_and_submit(ctx: ScheduleContext<'_>) -> SubmitSummary {
    let ScheduleContext {
        state,
        cache,
        tree_cache,
        tree_cache_capacity: _,
        loaded,
        required,
        camera_chunk,
        workers,
        settings,
        revision,
        job_factory,
    } = ctx;

    let camera_x = camera_chunk.0 as i64;
    let camera_z = camera_chunk.1 as i64;

    let mut needed: Vec<&ChunkKey> = required
        .iter()
        .filter(|key| {
            !loaded(key)
                && !state.is_pending(key)
                && !state.is_generating(key)
                && !state.is_failed(key)
        })
        .collect();
    needed.sort_unstable_by_key(|key| {
        let dx = key.coord.x as i64 - camera_x;
        let dz = key.coord.z as i64 - camera_z;
        dx * dx + dz * dz
    });

    let mut summary = SubmitSummary {
        ..Default::default()
    };

    for key in needed {
        let dx = key.coord.x as i64 - camera_x;
        let dz = key.coord.z as i64 - camera_z;

        if let Some(mesh_data) = cache.get(*key) {
            // Cached terrain mesh: check if we know there are no ponds.
            if state.has_ponds.get(key) == Some(&false) {
                state.queue_upload(*key, mesh_data, None);
                summary.uploads_queued += 1;
                continue;
            }

            // Submit a pond-only job for cached chunks.
            let job = job_factory(key, dx, dz, revision, settings, true);
            if workers.try_submit(job) {
                state.mark_submitted(*key);
                summary.submitted_count += 1;
                continue;
            } else {
                summary.queue_full = true;
                break;
            }
        }

        // No cached mesh: submit a full generation job.
        // Attach cached trees if available (reused across LOD changes).
        let tree_cache_key = TreeCacheKey {
            seed: key.seed,
            coord: ChunkCoordKey {
                x: key.coord.x,
                z: key.coord.z,
            },
        };
        let cached_trees = tree_cache.get(tree_cache_key);
        if cached_trees.is_some() {
            state.tree_cache_hits += 1;
        } else {
            state.tree_cache_misses += 1;
        }

        let mut job = job_factory(key, dx, dz, revision, settings, false);
        job.cached_trees = cached_trees;
        if workers.try_submit(job) {
            state.mark_submitted(*key);
            summary.submitted_count += 1;
            continue;
        } else {
            summary.queue_full = true;
            break;
        }
    }

    summary
}
