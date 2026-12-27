use godot::prelude::*;

use crate::terrain::streaming::manager::GiloChunkManager;
use crate::terrain::streaming::manager::results_free::{ApplyOutcome, ResultContext};
use crate::terrain::workers::GenerationResult;

impl GiloChunkManager {
    /// Handle a drained worker result.
    pub(super) fn handle_result(&mut self, result: GenerationResult, revision: u64) {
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
                m.tree_forest_density_micros,
                m.tree_patch_noise_micros,
                m.tree_biome_field_micros,
                m.tree_placement_prob_micros,
                m.tree_terrain_height_micros,
                m.tree_variant_scale_micros,
                m.tree_loop_total_micros,
                m.tree_hashing_early_reject_micros,
                m.tree_unaccounted_micros,
                m.tree_candidates,
                m.tree_accepted,
                m.tree_underwater_rejected,
            )
        });
        let (
            tree_forest_density_micros,
            tree_patch_noise_micros,
            tree_biome_field_micros,
            tree_placement_prob_micros,
            tree_terrain_height_micros,
            tree_variant_scale_micros,
            tree_loop_total_micros,
            tree_hashing_early_reject_micros,
            tree_unaccounted_micros,
            tree_candidates,
            tree_accepted,
            tree_underwater_rejected,
        ) = tree_timing.unwrap_or((0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0));

        let coord_x = result.coord.x;
        let coord_z = result.coord.z;
        let result_seed = result.seed;

        let outcome = crate::terrain::streaming::manager::results_free::apply_result(
            &mut self.state,
            &mut self.cache,
            result,
            &ctx,
        );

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
            }
            self.tree_forest_density_profile
                .record(tree_forest_density_micros);
            self.tree_patch_noise_profile
                .record(tree_patch_noise_micros);
            self.tree_biome_field_profile
                .record(tree_biome_field_micros);
            self.tree_placement_prob_profile
                .record(tree_placement_prob_micros);
            self.tree_terrain_height_profile
                .record(tree_terrain_height_micros);
            self.tree_variant_scale_profile
                .record(tree_variant_scale_micros);
            self.tree_loop_total_profile.record(tree_loop_total_micros);
            self.tree_hashing_early_reject_profile
                .record(tree_hashing_early_reject_micros);
            self.tree_unaccounted_profile
                .record(tree_unaccounted_micros);
            self.tree_candidates_count.record(tree_candidates as u128);
            self.tree_accepted_count.record(tree_accepted as u128);
            self.tree_underwater_rejected_count
                .record(tree_underwater_rejected as u128);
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
