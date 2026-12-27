use godot::prelude::*;

use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::manager::results_free::{ApplyOutcome, ResultContext};
use crate::terrain::workers::GenerationResult;

impl GiloChunkManager {
    /// Handle a drained worker result.
    pub(super) fn handle_result(&mut self, mut result: GenerationResult, revision: u64) {
        let ctx = ResultContext {
            revision,
            seed: self.active_seed,
            settings: self.settings_signature,
            chunk_size_bits: self.active_chunk_config.size.to_bits(),
            skirt_depth_bits: self.active_chunk_config.skirt_depth.to_bits(),
            required: &self.required,
            cache_capacity: self.cache_capacity_chunks.clamp(1, 512) as usize,
        };

        // Copy timing data before result is moved into apply_result
        let generation_micros = result.generation_micros;
        let mesh_data_micros = result.mesh_data_micros;
        let pond_micros = result.pond_micros;
        let profiled = result.profiled;
        let pond_only = result.pond_only;
        let stage_timings = result.mesh.as_ref().map(|m| m.stage_timings.clone());
        let tree_timing = result.mesh.as_ref().map(|m| {
            (
                m.tree_placement_micros,
                m.tree_candidates,
                m.tree_rejected_density_bound,
                m.tree_rejected_patch_bound,
                m.tree_rejected_full_density,
                m.tree_rejected_probability,
                m.tree_rejected_underwater,
                m.tree_rejected_slope,
                m.tree_accepted,
                m.tree_patch_noise_evals,
                m.tree_clearing_noise_evals,
            )
        });
        let (
            _tree_placement_micros,
            tree_candidates,
            tree_rejected_density_bound,
            tree_rejected_patch_bound,
            tree_rejected_full_density,
            tree_rejected_probability,
            tree_rejected_underwater,
            tree_rejected_slope,
            tree_accepted,
            tree_patch_noise_evals,
            tree_clearing_noise_evals,
        ) = tree_timing.unwrap_or((0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0));

        let coord_x = result.coord.x;
        let coord_z = result.coord.z;
        let result_seed = result.seed;

        // Extract freshly generated shadow trees for caching before result is moved.
        let shadow_trees = result.shadow_trees.take();

        let outcome = crate::terrain::streaming::manager::results_free::apply_result(
            &mut self.state,
            &mut self.cache,
            result,
            &ctx,
        );

        // Insert freshly generated trees into the tree cache for reuse across LODs.
        // Ignore stale revisions: if the result was skipped (stale/wrong seed/cache miss),
        // the trees are not cached. Only cache when a full mesh was produced.
        if let Some(trees) = shadow_trees {
            let tree_cache_key = crate::terrain::streaming::cache::TreeCacheKey {
                seed: result_seed,
                coord: crate::terrain::streaming::cache::ChunkCoordKey {
                    x: coord_x,
                    z: coord_z,
                },
            };
            let capacity = self.tree_cache_capacity_chunks.clamp(1, 4096) as usize;
            self.tree_cache.insert(tree_cache_key, trees, capacity);
        }

        // Record worker timing for profiled results. Skip pond-only jobs:
        // they do not run terrain or tree generation, so recording their
        // (zero) timings would skew the profile averages.
        if profiled && !pond_only {
            crate::terrain::streaming::manager::results_free::record_worker_timing(
                &mut self.generation_profile,
                &mut self.mesh_data_profile,
                &mut self.generation_pond_profile,
                generation_micros,
                mesh_data_micros,
                pond_micros,
            );
            if let Some(st) = &stage_timings {
                self.generation_height_profile.record(st.height_micros);
                self.generation_normals_profile.record(st.normals_micros);
                self.generation_curvature_profile
                    .record(st.curvature_micros);
                self.generation_shadow_profile.record(st.shadow_grid_micros);
                self.generation_tree_placement_profile
                    .record(st.tree_placement_micros);
                self.generation_tree_shadow_profile
                    .record(st.tree_shadow_micros);
                self.generation_surface_profile
                    .record(st.surface_appearance_micros);
                self.generation_pond_profile
                    .record(st.pond_generation_micros);
            }
            self.tree_candidates_count.record(tree_candidates as u128);
            self.tree_rejected_density_bound_count
                .record(tree_rejected_density_bound as u128);
            self.tree_rejected_patch_bound_count
                .record(tree_rejected_patch_bound as u128);
            self.tree_rejected_full_density_count
                .record(tree_rejected_full_density as u128);
            self.tree_rejected_probability_count
                .record(tree_rejected_probability as u128);
            self.tree_rejected_underwater_count
                .record(tree_rejected_underwater as u128);
            self.tree_rejected_slope_count
                .record(tree_rejected_slope as u128);
            self.tree_accepted_count.record(tree_accepted as u128);
            self.tree_patch_noise_evals_count
                .record(tree_patch_noise_evals as u128);
            self.tree_clearing_noise_evals_count
                .record(tree_clearing_noise_evals as u128);
        }

        match outcome {
            ApplyOutcome::Uploaded {
                min_height,
                max_height,
            }
            | ApplyOutcome::UploadedWithPonds {
                min_height,
                max_height,
            }
            | ApplyOutcome::UploadedWithoutPonds {
                min_height,
                max_height,
            } => {
                self.observe_height_bounds(min_height, max_height);
            }
            ApplyOutcome::CachedNotRequired => {}
            ApplyOutcome::Failed => {
                godot_error!(
                    "Chunk generation failed for ({}, {}), seed={}",
                    coord_x,
                    coord_z,
                    result_seed
                );
            }
            ApplyOutcome::SkippedStale
            | ApplyOutcome::SkippedWrongSeed
            | ApplyOutcome::SkippedCacheMiss => {}
        }
    }
}
