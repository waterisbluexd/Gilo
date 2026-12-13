use std::collections::HashSet;

use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::streaming::cache::ChunkKey;
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::streaming::manager::jobs::ChunkWorkers;
use crate::terrain::workers::GenerationJob;

/// Summary of a scheduling pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct SubmitSummary {
    pub needed_count: usize,
    pub submitted_count: usize,
    pub uploads_queued: usize,
    pub queue_full: bool,
}

/// Plan and submit jobs for needed chunks.
///
/// `loaded` reports whether a chunk is already loaded in the scene tree.
/// `job_factory(key, dx, dz, revision, settings, pond_only)` builds a
/// `GenerationJob` for the given chunk.
///
/// Returns a `SubmitSummary` describing what happened.
pub fn plan_and_submit(
    state: &mut StreamState,
    cache: &mut crate::terrain::streaming::cache::MeshCache,
    loaded: &dyn Fn(&ChunkKey) -> bool,
    required: &HashSet<ChunkKey>,
    camera_chunk: (i32, i32),
    workers: &dyn ChunkWorkers,
    settings: &TerrainSettings,
    revision: u64,
    job_factory: &dyn Fn(&ChunkKey, i64, i64, u64, &TerrainSettings, bool) -> GenerationJob,
) -> SubmitSummary {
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
        needed_count: needed.len(),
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
        let job = job_factory(key, dx, dz, revision, settings, false);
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
