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
        let profiled = result.profiled;

        let coord_x = result.coord.x;
        let coord_z = result.coord.z;
        let result_seed = result.seed;

        let outcome = crate::terrain::streaming::manager::results_free::apply_result(
            &mut self.state,
            &mut self.cache,
            result,
            &ctx,
        );

        // Record worker timing for profiled results
        crate::terrain::streaming::manager::results_free::record_worker_timing(
            &mut self.generation_profile,
            &mut self.mesh_data_profile,
            generation_micros,
            mesh_data_micros,
            profiled,
        );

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
