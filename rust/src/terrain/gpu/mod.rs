pub mod compute;

/// Debug-only GodotClass wrapper for GPU terrain height validation.
/// This is only used for Step 3 validation — not for normal gameplay.
///
/// NOTE: In godot-rust 0.5.5, RenderingDevice methods are not accessible
/// from Rust (RenderingDevice is in the special-cases list). All GPU
/// operations (pipeline creation, buffer upload, dispatch, readback) must
/// be performed from GDScript. This class provides CPU-side data and
/// settings packing for GDScript to use in GPU comparison.
///
/// # GPU Implementation Limitations
///
/// The following limitations apply to the current GPU implementation:
/// - Only height generation has been validated against the CPU reference.
/// - Curvature and shadow outputs are NOT yet validated.
/// - Surface data (biome weights, appearance colors) is NOT yet validated.
/// - Multiple presets of the same biome type are currently limited;
///   only one biome of each type is supported per chunk.
/// - Chunk dimensions are fixed for validation (128×128 resolution,
///   32.0 chunk size).
/// - GPU double-precision compatibility on Android needs investigation;
///   the shader uses `GL_ARB_gpu_shader_fp64` which may not be available
///   on all mobile GPUs.
/// - GPU performance has not yet been benchmarked against CPU generation.
///
/// The CPU terrain generation pipeline remains unchanged and is the
/// authoritative reference implementation.
use godot::builtin::PackedByteArray;
use godot::classes::Node3D;
use godot::prelude::*;

use crate::TerrainSettings;
use crate::terrain::biomes::biome_settings::{
    BaseTerrainSettings, BiomeProfile, BiomeSettings, WaterSettings,
};
use crate::terrain::biomes::flat_meadow::settings::FlatMeadowSettings;
use crate::terrain::biomes::rolling_hills::settings::RollingHillSettings;
use crate::terrain::gpu::compute::{
    GpuTerrainSettings, generate_permutation_table, pack_std140_settings,
};

#[derive(GodotClass)]
#[class(base = Node3D, init)]
pub struct GpuTerrainTest {
    base: Base<Node3D>,
}

#[godot_api]
impl GpuTerrainTest {
    #[allow(dead_code)]
    fn init(base: Base<Node3D>) -> Self {
        Self { base }
    }

    /// Generate CPU height data for a chunk and return as PackedFloat32Array.
    /// GDScript calls this to get the reference CPU heights for comparison.
    #[func]
    pub fn get_cpu_heights(&mut self, seed: i32, cx: i32, cz: i32) -> Variant {
        let data = generate_cpu_heights(seed as u32, cx, cz);
        Variant::from(data)
    }

    /// Pack terrain settings into std140 layout and return as PackedByteArray.
    /// GDScript calls this to get settings bytes for the GPU uniform buffer.
    #[func]
    pub fn pack_settings(&mut self, seed: i32, cx: i32, cz: i32) -> Variant {
        let settings = TerrainSettings::default();
        let gpu_settings = terrain_settings_to_gpu(&settings, seed as u32, cx, cz);
        let bytes = pack_std140_settings(&gpu_settings);
        Variant::from(bytes)
    }

    /// Return the ValueNoise2 permutation table as PackedByteArray.
    /// GDScript uploads this to the GPU storage buffer.
    /// Seed 0 maps to seed 1, matching ValueNoise2::new behavior.
    #[func]
    pub fn get_permutation_table(&mut self, seed: i32) -> Variant {
        let effective_seed = if seed == 0 { 1u32 } else { seed as u32 };
        let bytes = generate_permutation_table(effective_seed);
        Variant::from(bytes)
    }

    /// Generate CPU height data with custom biome and pond settings.
    /// biome_type: 0 = FlatMeadow, 1 = RollingHills, 2 = Blended (both).
    /// pond_enabled: whether pond carving is active.
    #[func]
    pub fn get_cpu_heights_custom(
        &mut self,
        seed: i32,
        cx: i32,
        cz: i32,
        biome_type: i32,
        pond_enabled: bool,
    ) -> Variant {
        use crate::terrain::generation::{ChunkConfig, generate_with_config};
        let settings = build_custom_settings(seed as u32, cx, cz, biome_type, pond_enabled);
        let data = generate_with_config(
            seed as u32,
            cx,
            cz,
            &settings,
            ChunkConfig::default(),
            false,
        );
        Variant::from(data.heights)
    }

    /// Pack custom terrain settings into std140 layout for GPU upload.
    /// biome_type: 0 = FlatMeadow, 1 = RollingHills, 2 = Blended (both).
    /// pond_enabled: whether pond carving is active.
    #[func]
    pub fn pack_settings_custom(
        &mut self,
        seed: i32,
        cx: i32,
        cz: i32,
        biome_type: i32,
        pond_enabled: bool,
    ) -> Variant {
        let settings = build_custom_settings(seed as u32, cx, cz, biome_type, pond_enabled);
        let gpu_settings = terrain_settings_to_gpu(&settings, seed as u32, cx, cz);
        let bytes = pack_std140_settings(&gpu_settings);
        Variant::from(bytes)
    }

    /// Compare GPU height bytes against CPU heights.
    /// GDScript passes the read-back GPU height bytes and this method
    /// computes max/mean/RMS errors and returns a summary string.
    /// Returns an error string if NaN, infinity, or size mismatch is detected.
    /// biome_type: 0 = FlatMeadow, 1 = RollingHills, 2 = Blended.
    /// pond_enabled: whether pond carving is active on both CPU and GPU.
    #[func]
    pub fn compare_heights(
        &mut self,
        seed: i32,
        cx: i32,
        cz: i32,
        biome_type: i32,
        pond_enabled: bool,
        gpu_bytes: PackedByteArray,
    ) -> String {
        use crate::terrain::generation::{ChunkConfig, generate_with_config};
        let settings = build_custom_settings(seed as u32, cx, cz, biome_type, pond_enabled);
        let config = ChunkConfig::default();
        let data = generate_with_config(seed as u32, cx, cz, &settings, config, false);
        let cpu_heights = data.heights;
        let side = cpu_heights.len().isqrt();
        if side * side != cpu_heights.len() {
            return "ERROR: CPU height count is not a perfect square".into();
        }

        if gpu_bytes.len() % 4 != 0 {
            return format!(
                "FAIL: GPU byte count is not a multiple of four: {}",
                gpu_bytes.len()
            );
        }
        let num_floats = gpu_bytes.len() / 4;
        if num_floats != cpu_heights.len() {
            return format!(
                "FAIL: Size mismatch: CPU={} GPU={} bytes={}",
                cpu_heights.len(),
                num_floats,
                gpu_bytes.len()
            );
        }

        let mut max_error: f64 = 0.0;
        let mut mean_error: f64 = 0.0;
        let mut rms_error: f64 = 0.0;
        let mut mismatch_count: u64 = 0;
        let mut worst_cpu = 0.0f32;
        let mut worst_gpu = 0.0f32;
        let mut worst_x = 0i32;
        let mut worst_z = 0i32;

        for i in 0..cpu_heights.len() {
            let offset = i * 4;
            let h_gpu = f32::from_le_bytes([
                gpu_bytes[offset],
                gpu_bytes[offset + 1],
                gpu_bytes[offset + 2],
                gpu_bytes[offset + 3],
            ]);

            // Reject NaN and infinity in GPU output.
            if h_gpu.is_nan() || h_gpu.is_infinite() {
                return format!(
                    "FAIL: GPU height at index {} ({}, {}) is NaN or infinity",
                    i,
                    i % side,
                    i / side
                );
            }

            let h_cpu = cpu_heights[i];
            let error = (h_cpu - h_gpu).abs() as f64;
            max_error = max_error.max(error);
            mean_error += error;
            rms_error += error * error;
            if error > 0.001 {
                mismatch_count += 1;
            }
            if error >= max_error {
                worst_cpu = h_cpu;
                worst_gpu = h_gpu;
                worst_x = (i % side) as i32;
                worst_z = (i / side) as i32;
            }
        }

        mean_error /= cpu_heights.len() as f64;
        rms_error = (rms_error / cpu_heights.len() as f64).sqrt();

        let status = if mismatch_count == 0 { "PASS" } else { "FAIL" };
        format!(
            "{}: CPU vs GPU: max_err={:.6} mean_err={:.6} rms_err={:.6} mismatches={}/{} worst_at=({},{}) cpu={:.6} gpu={:.6}",
            status,
            max_error,
            mean_error,
            rms_error,
            mismatch_count,
            cpu_heights.len(),
            worst_x,
            worst_z,
            worst_cpu,
            worst_gpu
        )
    }

    /// Compare GPU curvature bytes against CPU curvature.
    /// biome_type: 0 = FlatMeadow, 1 = RollingHills, 2 = Blended.
    /// pond_enabled: whether pond carving is active.
    #[func]
    pub fn compare_curvature(
        &mut self,
        seed: i32,
        cx: i32,
        cz: i32,
        biome_type: i32,
        pond_enabled: bool,
        gpu_bytes: PackedByteArray,
    ) -> String {
        let cpu_curvature = compute_cpu_curvature(seed as u32, cx, cz, biome_type, pond_enabled);
        let side = cpu_curvature.len().isqrt();
        if side * side != cpu_curvature.len() {
            return "ERROR: CPU curvature count is not a perfect square".into();
        }

        let num_floats = gpu_bytes.len() / 4;
        if num_floats != cpu_curvature.len() {
            return format!(
                "FAIL: Curvature size mismatch: CPU={} GPU={} bytes={}",
                cpu_curvature.len(),
                num_floats,
                gpu_bytes.len()
            );
        }

        let mut max_error: f64 = 0.0;
        let mut mean_error: f64 = 0.0;
        let mut rms_error: f64 = 0.0;
        let mut mismatch_count: u64 = 0;
        let mut worst_cpu = 0.0f32;
        let mut worst_gpu = 0.0f32;
        let mut worst_x = 0i32;
        let mut worst_z = 0i32;

        for i in 0..cpu_curvature.len() {
            let offset = i * 4;
            let h_gpu = f32::from_le_bytes([
                gpu_bytes[offset],
                gpu_bytes[offset + 1],
                gpu_bytes[offset + 2],
                gpu_bytes[offset + 3],
            ]);

            if h_gpu.is_nan() || h_gpu.is_infinite() {
                return format!(
                    "FAIL: GPU curvature at index {} ({}, {}) is NaN or infinity",
                    i,
                    i % side,
                    i / side
                );
            }

            let h_cpu = cpu_curvature[i];
            let error = (h_cpu - h_gpu).abs() as f64;
            max_error = max_error.max(error);
            mean_error += error;
            rms_error += error * error;
            if error > 0.001 {
                mismatch_count += 1;
            }
            if error >= max_error {
                worst_cpu = h_cpu;
                worst_gpu = h_gpu;
                worst_x = (i % side) as i32;
                worst_z = (i / side) as i32;
            }
        }

        mean_error /= cpu_curvature.len() as f64;
        rms_error = (rms_error / cpu_curvature.len() as f64).sqrt();

        let status = if mismatch_count == 0 { "PASS" } else { "FAIL" };
        format!(
            "{}: Curvature CPU vs GPU: max_err={:.6} mean_err={:.6} rms_err={:.6} mismatches={}/{} worst_at=({},{}) cpu={:.6} gpu={:.6}",
            status,
            max_error,
            mean_error,
            rms_error,
            mismatch_count,
            cpu_curvature.len(),
            worst_x,
            worst_z,
            worst_cpu,
            worst_gpu
        )
    }

    /// No-op init (GPU resources are created from GDScript).
    #[func]
    pub fn init_gpu(&mut self) -> bool {
        godot_print!("GpuTerrainTest: GPU resources must be initialized from GDScript");
        true
    }

    /// No-op free (GPU resources are freed from GDScript).
    #[func]
    pub fn free_gpu(&mut self) {
        godot_print!("GpuTerrainTest: GPU resources must be freed from GDScript");
    }
}

/// Convert TerrainSettings to GpuTerrainSettings for a specific chunk.
fn terrain_settings_to_gpu(
    settings: &TerrainSettings,
    seed: u32,
    cx: i32,
    cz: i32,
) -> GpuTerrainSettings {
    use crate::terrain::biomes::biome_settings::BiomeProfile;

    let base = &settings.base;
    let water = &settings.water;
    let biome = settings.biomes.first();

    let flat_meadow = settings
        .biomes
        .iter()
        .find_map(|biome| match biome.profile {
            BiomeProfile::FlatMeadow(profile) => Some(profile.sanitized()),
            BiomeProfile::RollingHills(_) => None,
        })
        .unwrap_or_default();
    let rolling_hills = settings
        .biomes
        .iter()
        .find_map(|biome| match biome.profile {
            BiomeProfile::RollingHills(profile) => Some(profile.sanitized()),
            BiomeProfile::FlatMeadow(_) => None,
        })
        .unwrap_or_default();

    let mut biome_threshold_min = [0.0; 4];
    let mut biome_threshold_max = [0.0; 4];
    let mut biome_blend_width = [0.0; 4];
    let mut biome_height_influence = [0.0; 4];
    let mut biome_profile = [0; 4];
    for (index, biome) in settings.biomes.iter().take(4).enumerate() {
        if biome.enabled {
            biome_threshold_min[index] = biome.threshold_min as f32;
            biome_threshold_max[index] = biome.threshold_max as f32;
            biome_blend_width[index] = biome.blend_width as f32;
            biome_height_influence[index] = biome.height_influence as f32;
            biome_profile[index] = match biome.profile {
                BiomeProfile::FlatMeadow(_) => 0,
                BiomeProfile::RollingHills(_) => 1,
            };
        } else {
            biome_threshold_min[index] = 1.0;
            biome_threshold_max[index] = 0.0;
        }
    }

    GpuTerrainSettings {
        seed,
        chunk_size: 32.0,
        resolution: 128,
        spacing: 32.0 / 128.0,
        origin_x: cx as f32 * 32.0 - 16.0,
        origin_z: cz as f32 * 32.0 - 16.0,
        base_elevation: base.elevation as f32,
        base_elevation_variation: base.elevation_variation as f32,
        base_noise_scale: base.noise_scale as f32,
        water_level: water.water_level as f32,
        pond_enabled: if water.enabled && water.pond_enabled {
            1.0
        } else {
            0.0
        },
        pond_warp_strength: water.pond_warp_strength as f32,
        pond_warp_scale: water.pond_warp_scale as f32,
        pond_depth: water.pond_depth as f32,
        pond_cell_size: water.pond_cell_size as f32,
        pond_radius: water.pond_radius as f32,
        pond_center_jitter: water.pond_center_jitter as f32,
        pond_density: water.pond_density as f32,
        biome_count: settings.biomes.len().min(4) as i32,
        biome_threshold_min,
        biome_threshold_max,
        biome_blend_width,
        biome_height_influence,
        biome_profile: if biome.is_some() {
            biome_profile
        } else {
            [0; 4]
        },
        fm_base_height: flat_meadow.base_height as f32,
        fm_broad_variation_strength: flat_meadow.broad_variation_strength as f32,
        fm_medium_variation_strength: flat_meadow.medium_variation_strength as f32,
        fm_fine_variation_strength: flat_meadow.fine_variation_strength as f32,
        fm_plateau_influence: flat_meadow.plateau_influence as f32,
        fm_plateau_softness: flat_meadow.plateau_softness as f32,
        fm_terrain_height_scale: flat_meadow.terrain_height_scale as f32,
        fm_noise_scale: flat_meadow.noise_scale as f32,
        fm_golden_coverage: flat_meadow.golden_coverage as f32,
        rh_base_height: rolling_hills.base_height as f32,
        rh_base_width: rolling_hills.base_width as f32,
        rh_hill_height: rolling_hills.hill_height as f32,
        rh_hill_frequency: rolling_hills.hill_frequency as f32,
        rh_effective_frequency: (rolling_hills.hill_frequency / rolling_hills.base_width) as f32,
        rh_smoothness: rolling_hills.smoothness as f32,
        rh_fine_variation_strength: rolling_hills.fine_variation_strength as f32,
        rh_terrain_height_scale: rolling_hills.terrain_height_scale as f32,
        rh_noise_scale: rolling_hills.noise_scale as f32,
        _pad0: 0.0,
        _pad1: 0.0,
        _pad2: 0.0,
    }
}

/// Generate CPU height data for comparison.
fn generate_cpu_heights(seed: u32, cx: i32, cz: i32) -> Vec<f32> {
    use crate::terrain::generation::{ChunkConfig, generate_with_config};
    let settings = build_custom_settings(seed, cx, cz, 0, true);
    let config = ChunkConfig::default();
    let data = generate_with_config(seed, cx, cz, &settings, config, false);

    data.heights
}

/// Compute CPU curvature for all vertices using clamped edge handling,
/// matching the GPU computation approach exactly.
fn compute_cpu_curvature(_seed: u32, _cx: i32, _cz: i32, biome_type: i32, pond_enabled: bool) -> Vec<f32> {
    use crate::terrain::generation::{ChunkConfig, generate_with_config};
    let settings = build_custom_settings(_seed, _cx, _cz, biome_type, pond_enabled);
    let config = ChunkConfig::default();
    let data = generate_with_config(_seed, _cx, _cz, &settings, config, false);

    let resolution = config.resolution;
    let side = resolution + 1;
    let heights = &data.heights;

    let mut curvature = Vec::with_capacity(side * side);

    for row in 0..side {
        for col in 0..side {
            let index = row * side + col;
            let h = heights[index];

            // Get neighbors with edge clamping (same as GPU shader).
            let xm1 = col.max(1) - 1;
            let xp1 = (col + 1).min(side - 1);
            let xm2 = col.max(2) - 2;
            let xp2 = (col + 2).min(side - 1);
            let zm1 = row.max(1) - 1;
            let zp1 = (row + 1).min(side - 1);
            let zm2 = row.max(2) - 2;
            let zp2 = (row + 2).min(side - 1);

            let h_xm1 = heights[row * side + xm1];
            let h_xp1 = heights[row * side + xp1];
            let h_zm1 = heights[zm1 * side + col];
            let h_zp1 = heights[zp1 * side + col];
            let h_xm2 = heights[row * side + xm2];
            let h_xp2 = heights[row * side + xp2];
            let h_zm2 = heights[zm2 * side + col];
            let h_zp2 = heights[zp2 * side + col];

            let laplacian = h_xm1 + h_xp1 + h_zm1 + h_zp1 - 4.0 * h;
            let next_laplacian = h_xm2 + h_xp2 + h_zm2 + h_zp2 - 4.0 * h;

            let curv = ((-laplacian * 0.1).clamp(-0.2, 0.2)
                + (-next_laplacian * 0.015).clamp(-0.22, 0.22))
                * 10.0;

            curvature.push(curv);
        }
    }

    curvature
}

/// Build custom TerrainSettings for GPU validation.
/// biome_type: 0 = FlatMeadow, 1 = RollingHills, 2 = Blended (both).
/// pond_enabled: whether pond carving is active.
fn build_custom_settings(
    _seed: u32,
    _cx: i32,
    _cz: i32,
    biome_type: i32,
    pond_enabled: bool,
) -> TerrainSettings {
    let base = BaseTerrainSettings::default();
    let mut water = WaterSettings::default();
    water.pond_enabled = pond_enabled;

    let biomes = match biome_type {
        0 => {
            // FlatMeadow only: full elevation range
            vec![BiomeSettings {
                enabled: true,
                threshold_min: 0.0,
                threshold_max: 1.0,
                blend_width: 0.1,
                height_influence: 1.0,
                surface_variation_influence: 1.0,
                tree_density: 0.0,
                tree_oak_ratio: 0.6,
                appearance: Default::default(),
                profile: BiomeProfile::FlatMeadow(FlatMeadowSettings::default()),
            }]
        }
        1 => {
            // RollingHills only: full elevation range
            vec![BiomeSettings {
                enabled: true,
                threshold_min: 0.0,
                threshold_max: 1.0,
                blend_width: 0.1,
                height_influence: 1.0,
                surface_variation_influence: 1.0,
                tree_density: 0.0,
                tree_oak_ratio: 0.6,
                appearance: Default::default(),
                profile: BiomeProfile::RollingHills(RollingHillSettings::default()),
            }]
        }
        2 => {
            // Blended: FlatMeadow (0.0-0.5) + RollingHills (0.5-1.0)
            vec![
                BiomeSettings {
                    enabled: true,
                    threshold_min: 0.0,
                    threshold_max: 0.5,
                    blend_width: 0.1,
                    height_influence: 1.0,
                    surface_variation_influence: 1.0,
                    tree_density: 0.0,
                    tree_oak_ratio: 0.6,
                    appearance: Default::default(),
                    profile: BiomeProfile::FlatMeadow(FlatMeadowSettings::default()),
                },
                BiomeSettings {
                    enabled: true,
                    threshold_min: 0.5,
                    threshold_max: 1.0,
                    blend_width: 0.1,
                    height_influence: 1.0,
                    surface_variation_influence: 1.0,
                    tree_density: 0.0,
                    tree_oak_ratio: 0.6,
                    appearance: Default::default(),
                    profile: BiomeProfile::RollingHills(RollingHillSettings::default()),
                },
            ]
        }
        _ => {
            // Fallback to FlatMeadow default
            vec![BiomeSettings::default()]
        }
    };

    TerrainSettings {
        base,
        biomes,
        water,
        forest: Default::default(),
    }
}
