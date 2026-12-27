pub use crate::terrain::biomes::biome_settings::TerrainSettings;

pub const DEFAULT_CHUNK_RESOLUTION: usize = 128;
pub const DEFAULT_CHUNK_SIZE: f64 = 32.0;
pub const MIN_CHUNK_RESOLUTION: usize = 1;
pub const MAX_CHUNK_RESOLUTION: usize = 512;
pub const MIN_CHUNK_SIZE: f64 = 1.0;
pub const MAX_CHUNK_SIZE: f64 = 512.0;

pub(super) const WORLD_SCALE: f64 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChunkConfig {
    pub size: f64,
    pub resolution: usize,
    pub skirt_depth: f32,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            size: DEFAULT_CHUNK_SIZE,
            resolution: DEFAULT_CHUNK_RESOLUTION,
            skirt_depth: 0.0,
        }
    }
}

impl ChunkConfig {
    pub fn sanitized(self) -> Self {
        Self {
            size: if self.size.is_finite() {
                self.size.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE)
            } else {
                DEFAULT_CHUNK_SIZE
            },
            resolution: self
                .resolution
                .clamp(MIN_CHUNK_RESOLUTION, MAX_CHUNK_RESOLUTION),
            skirt_depth: self.skirt_depth,
        }
    }
}

#[derive(Clone)]
pub struct TerrainData {
    pub resolution: usize,
    pub size: f32,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub heights: Vec<f32>,
    pub normals: Vec<[f32; 3]>,
    pub surface_data: Vec<[f32; 4]>,
    pub surface_aux: Vec<[f32; 2]>,
    pub appearance: Vec<[f32; 4]>,
    pub min_height: f32,
    pub max_height: f32,
    pub triangle_count: usize,
    pub generation_micros: u128,
    /// Deterministic tree instances for this chunk.
    pub trees: Vec<TreeInstance>,
    /// Per-stage tree generation timings (micros). Estimated; zero when
    /// trees are disabled or a stage never runs.
    pub tree_forest_density_micros: u128,
    pub tree_biome_field_micros: u128,
    pub tree_placement_prob_micros: u128,
    pub tree_terrain_height_micros: u128,
    pub tree_variant_scale_micros: u128,
    pub tree_loop_total_micros: u128,
    pub tree_hashing_early_reject_micros: u128,
    pub tree_unaccounted_micros: u128,
    pub tree_candidates: u64,
    pub tree_accepted: u64,
    pub tree_underwater_rejected: u64,
    /// Per-stage generation timings (micros). Zero when profiling disabled.
    pub stage_timings: StageTimings,
}

/// A single tree instance placed on the terrain.
#[derive(Clone, Copy, Debug)]
pub struct TreeInstance {
    /// World position (x, y, z).
    pub position: [f32; 3],
    /// Tree type: 0 = oak, 1 = pine, 2 = third type.
    pub tree_type: u8,
    /// Uniform scale multiplier.
    pub scale: f32,
}

/// Per-stage terrain generation timings in microseconds. All fields are zero
/// when profiling is disabled (profile=false).
///
/// Normals and curvature are measured separately to avoid double-counting.
/// Surface/appearance is measured separately from normals/curvature.
/// The sum of all measured stages approximates total_generation_micros;
/// any remainder is unaccounted overhead.
#[derive(Clone, Debug, Default)]
pub struct StageTimings {
    pub height_micros: u128,
    pub normals_micros: u128,
    pub curvature_micros: u128,
    pub shadow_grid_micros: u128,
    pub tree_placement_micros: u128,
    pub tree_loop_total_micros: u128,
    pub tree_hashing_early_reject_micros: u128,
    pub tree_unaccounted_micros: u128,
    pub tree_shadow_micros: u128,
    pub surface_appearance_micros: u128,
    pub pond_generation_micros: u128,
    pub mesh_packing_micros: u128,
    pub total_generation_micros: u128,
}

impl StageTimings {
    /// Sum of all individually measured stage timings (micros).
    pub fn measured_sum_micros(&self) -> u128 {
        self.height_micros
            + self.normals_micros
            + self.curvature_micros
            + self.shadow_grid_micros
            + self.tree_placement_micros
            + self.tree_loop_total_micros
            + self.tree_hashing_early_reject_micros
            + self.tree_unaccounted_micros
            + self.tree_shadow_micros
            + self.surface_appearance_micros
            + self.pond_generation_micros
            + self.mesh_packing_micros
    }

    /// Unaccounted time: total minus the sum of measured stages (micros).
    pub fn unaccounted_micros(&self) -> u128 {
        self.total_generation_micros
            .saturating_sub(self.measured_sum_micros())
    }

    /// Percentage of total generation time spent on height + surface
    /// generation (height + normals + curvature + surface_appearance).
    pub fn height_surface_percentage(&self) -> f64 {
        if self.total_generation_micros == 0 {
            return 0.0;
        }
        let height_surface = self.height_micros
            + self.normals_micros
            + self.curvature_micros
            + self.surface_appearance_micros;
        height_surface as f64 / self.total_generation_micros as f64 * 100.0
    }
}
