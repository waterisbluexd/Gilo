use std::collections::HashSet;

use crate::terrain::streaming::cache::{ChunkKey, MeshCache, cache_completed_mesh};
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::streaming::profiling::ProfileCounter;
use crate::terrain::workers::GenerationResult;

/// Context for applying a worker result.
pub struct ResultContext<'a> {
    pub revision: u64,
    pub seed: u32,
    pub settings: u64,
    pub chunk_size_bits: u64,
    pub skirt_depth_bits: u32,
    pub required: &'a HashSet<ChunkKey>,
    pub cache_capacity: usize,
}

/// Outcome of applying a worker result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ApplyOutcome {
    /// Full result uploaded to pending_uploads. Carries height bounds.
    Uploaded { min_height: f32, max_height: f32 },
    /// Pond-only result uploaded (terrain with ponds). Carries height bounds.
    UploadedWithPonds { min_height: f32, max_height: f32 },
    /// Pond-only failure uploaded terrain without ponds. Carries height bounds.
    UploadedWithoutPonds { min_height: f32, max_height: f32 },
    /// Full job result was cached but chunk is no longer required.
    CachedNotRequired,
    /// Full job failed, recorded in failed_keys.
    Failed,
    /// Result skipped: stale revision.
    SkippedStale,
    /// Result skipped: seed mismatch.
    SkippedWrongSeed,
    /// Pond-only result skipped: cache miss (cache evicted before result).
    SkippedCacheMiss,
}

/// Construct a ChunkKey from a GenerationResult and context.
fn key_for_result(result: &GenerationResult, ctx: &ResultContext) -> ChunkKey {
    ChunkKey {
        seed: ctx.seed,
        coord: crate::terrain::streaming::cache::ChunkCoordKey {
            x: result.coord.x,
            z: result.coord.z,
        },
        settings: ctx.settings,
        chunk_size_bits: ctx.chunk_size_bits,
        chunk_resolution: result.resolution,
        skirt_depth_bits: ctx.skirt_depth_bits,
    }
}

/// Apply a drained worker result to state and cache.
///
/// Returns an `ApplyOutcome` describing what was done. The caller is
/// responsible for any Godot side effects (godot_error!, scene attachment,
/// observe_height_bounds).
pub fn apply_result(
    state: &mut StreamState,
    cache: &mut MeshCache,
    result: GenerationResult,
    ctx: &ResultContext,
) -> ApplyOutcome {
    if result.revision != ctx.revision {
        return ApplyOutcome::SkippedStale;
    }
    if result.seed != ctx.seed {
        return ApplyOutcome::SkippedWrongSeed;
    }
    let key = key_for_result(&result, ctx);
    state.mark_result_received(&key);

    match (
        result.pond_only,
        result.mesh.is_some(),
        result.pond_mesh_data.is_some(),
    ) {
        // Full job with mesh.
        (false, true, _) => {
            let mesh = result.mesh.unwrap();
            let min_height = mesh.min_height;
            let max_height = mesh.max_height;
            let capacity = ctx.cache_capacity.clamp(1, 512);
            let (required, evicted) = cache_completed_mesh(
                cache,
                key,
                mesh.clone(),
                ctx.required.contains(&key),
                capacity,
            );
            for evicted_key in evicted {
                state.has_ponds.remove(&evicted_key);
            }
            if !required {
                return ApplyOutcome::CachedNotRequired;
            }
            let has_ponds = result
                .pond_mesh_data
                .as_ref()
                .is_some_and(|d| !d.vertices.is_empty());
            state.has_ponds.insert(key, has_ponds);
            state.queue_upload(key, mesh, result.pond_mesh_data);
            ApplyOutcome::Uploaded {
                min_height,
                max_height,
            }
        }
        // Full job without mesh (failed).
        (false, false, _) => {
            state.mark_failed(key);
            ApplyOutcome::Failed
        }
        // Pond-only job failed (no pond data produced).
        (true, false, false) => {
            // If cache still has mesh, upload terrain without ponds.
            // Never mark as failed.
            if let Some(cached_mesh) = cache.get(key) {
                let min_height = cached_mesh.min_height;
                let max_height = cached_mesh.max_height;
                state.has_ponds.insert(key, false);
                state.queue_upload(key, cached_mesh, None);
                ApplyOutcome::UploadedWithoutPonds {
                    min_height,
                    max_height,
                }
            } else {
                ApplyOutcome::SkippedCacheMiss
            }
        }
        // Pond-only job succeeded with pond data.
        (true, false, true) => {
            if let Some(cached_mesh) = cache.get(key) {
                let min_height = cached_mesh.min_height;
                let max_height = cached_mesh.max_height;
                let has_ponds = !result.pond_mesh_data.as_ref().unwrap().vertices.is_empty();
                state.has_ponds.insert(key, has_ponds);
                state.queue_upload(key, cached_mesh, result.pond_mesh_data);
                ApplyOutcome::UploadedWithPonds {
                    min_height,
                    max_height,
                }
            } else {
                ApplyOutcome::SkippedCacheMiss
            }
        }
        // Unreachable: pond-only jobs always have mesh=None.
        (true, true, _) => unreachable!("pond-only job with mesh"),
    }
}

/// Record worker timing for profiled results.
///
/// Only records when `profiled` is true, matching the condition under which
/// workers measure their execution time.
pub fn record_worker_timing(
    generation_profile: &mut ProfileCounter,
    mesh_data_profile: &mut ProfileCounter,
    pond_profile: &mut ProfileCounter,
    generation_micros: u128,
    mesh_data_micros: u128,
    pond_micros: u128,
    profiled: bool,
) {
    if profiled {
        generation_profile.record(generation_micros);
        mesh_data_profile.record(mesh_data_micros);
        pond_profile.record(pond_micros);
    }
}
