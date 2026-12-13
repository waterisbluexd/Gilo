use std::collections::HashSet;

use crate::terrain::streaming::cache::{cache_completed_mesh, ChunkCoordKey, ChunkKey, MeshCache};
use crate::terrain::streaming::manager::state::StreamState;
use crate::terrain::workers::GenerationResult;

/// Context for applying a worker result.
pub struct ResultContext {
    pub revision: u64,
    pub seed: u32,
    pub settings: u64,
    pub chunk_size_bits: u64,
    pub chunk_resolution: usize,
    pub required: HashSet<ChunkKey>,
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
        coord: ChunkCoordKey { x: result.coord.x, z: result.coord.z },
        settings: ctx.settings,
        chunk_size_bits: ctx.chunk_size_bits,
        chunk_resolution: ctx.chunk_resolution,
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

    match result.mesh {
        Some(mesh) => {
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
                return ApplyOutcome::SkippedCacheMiss;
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
        None => {
            if result.pond_only && result.pond_mesh_data.is_none() {
                // Pond-only job failed (no pond data produced): if cache still
                // has mesh, upload terrain without ponds. Never mark as failed.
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
            } else if result.pond_only {
                // Successful pond-only job: upload terrain with ponds.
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
            } else {
                match result.pond_mesh_data {
                    Some(pond_data) => {
                        if let Some(cached_mesh) = cache.get(key) {
                            let min_height = cached_mesh.min_height;
                            let max_height = cached_mesh.max_height;
                            let has_ponds = !pond_data.vertices.is_empty();
                            state.has_ponds.insert(key, has_ponds);
                            state.queue_upload(key, cached_mesh, Some(pond_data));
                            ApplyOutcome::UploadedWithPonds {
                                min_height,
                                max_height,
                            }
                        } else {
                            ApplyOutcome::SkippedCacheMiss
                        }
                    }
                    None => {
                        state.mark_failed(key);
                        ApplyOutcome::Failed
                    }
                }
            }
        }
    }
}
