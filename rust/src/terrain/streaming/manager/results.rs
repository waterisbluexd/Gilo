use godot::prelude::*;

use crate::terrain::streaming::cache::{cache_completed_mesh, ChunkKey};
use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::profiling::is_current_revision;
use crate::terrain::water::pond_mesh::PondMeshData;

impl GiloChunkManager {
    /// Handle a drained worker result. Returns `true` if the result was
    /// consumed (either uploaded or recorded as failed), `false` if it was
    /// skipped (stale revision, wrong seed, cache miss).
    pub(super) fn handle_result(
        &mut self,
        result: crate::terrain::workers::GenerationResult,
        revision: u64,
    ) -> bool {
        if !is_current_revision(result.revision, revision) {
            return false;
        }
        let key = self.key(result.coord.x, result.coord.z);
        if result.seed != key.seed {
            return false;
        }
        self.state.mark_result_received(&key);

        match result.mesh {
            Some(ref mesh) => {
                self.handle_full_result(key, mesh.clone(), result);
                true
            }
            None => {
                if result.pond_only {
                    // Pond-only job failed: if cache still has the mesh, upload
                    // terrain without ponds. Never mark as failed.
                    self.handle_pond_only_failure(key);
                    true
                } else {
                    match result.pond_mesh_data {
                        Some(pond_data) => {
                            self.handle_pond_only_result(key, pond_data);
                            true
                        }
                        None => {
                            self.handle_failed_result(key);
                            true
                        }
                    }
                }
            }
        }
    }

    fn handle_full_result(
        &mut self,
        key: ChunkKey,
        mesh: std::sync::Arc<crate::terrain::mesh::MeshData>,
        result: crate::terrain::workers::GenerationResult,
    ) {
        if self.profiling_enabled {
            self.generation_profile.record(result.generation_micros);
            if result.profiled {
                self.mesh_data_profile.record(result.mesh_data_micros);
            }
        }
        self.observe_height_bounds(mesh.min_height, mesh.max_height);
        let capacity = self.cache_capacity_chunks.clamp(1, 512) as usize;
        let (required, evicted) = cache_completed_mesh(
            &mut self.cache,
            key,
            mesh.clone(),
            self.required.contains(&key),
            capacity,
        );
        // Prune has_ponds for evicted entries.
        for evicted_key in evicted {
            self.state.has_ponds.remove(&evicted_key);
        }
        if !required {
            return;
        }
        let has_ponds = result
            .pond_mesh_data
            .as_ref()
            .is_some_and(|d| !d.vertices.is_empty());
        self.state.has_ponds.insert(key, has_ponds);
        self.state.queue_upload(key, mesh, result.pond_mesh_data);
    }

    fn handle_pond_only_result(&mut self, key: ChunkKey, pond_data: PondMeshData) {
        let Some(cached_mesh) = self.cache.get(key) else {
            // Cache evicted before result processed; will be retried
            // as a full job on the next frame.
            return;
        };
        self.observe_height_bounds(cached_mesh.min_height, cached_mesh.max_height);
        let has_ponds = !pond_data.vertices.is_empty();
        self.state.has_ponds.insert(key, has_ponds);
        self.state.queue_upload(key, cached_mesh, Some(pond_data));
    }

    fn handle_pond_only_failure(&mut self, key: ChunkKey) {
        // Pond-only job failed. If we have a cached mesh, upload terrain
        // without ponds instead of failing the whole chunk.
        if let Some(cached_mesh) = self.cache.get(key) {
            self.observe_height_bounds(cached_mesh.min_height, cached_mesh.max_height);
            self.state.has_ponds.insert(key, false);
            self.state.queue_upload(key, cached_mesh, None);
        }
        // If cache entry is gone, just return; the next frame submits a full job.
    }

    fn handle_failed_result(&mut self, key: ChunkKey) {
        godot_error!(
            "Chunk generation failed for ({}, {}), seed={}",
            key.coord.x,
            key.coord.z,
            key.seed
        );
        self.state.mark_failed(key);
    }
}
