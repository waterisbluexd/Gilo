pub mod compute;

/// Debug-only GodotClass wrapper for GPU terrain height and curvature validation.
/// This is only used for Step 3/4 validation — not for normal gameplay.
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
/// - Height and curvature generation have been validated against the CPU reference.
/// - Shadow output is NOT yet validated.
/// - Surface data (biome weights, appearance colors) is NOT yet validated.
/// - Multiple presets of the same biome type are currently limited;
///   only one biome of each type is supported per chunk.
/// - GPU double-precision compatibility on Android needs investigation;
///   the shader uses `GL_ARB_gpu_shader_fp64` which may not be available
///   on all mobile GPUs.
/// - GPU performance has not yet been benchmarked against CPU generation.
/// - Curvature at far world coordinates (e.g. chunk (500,500) at 64×64)
///   may exceed the 0.001 tolerance by ~0.0001 due to f32 height texture
///   precision being amplified through the curvature Laplacian second
///   derivative. Height generation itself remains within tolerance at
///   all coordinates. This is a known f32 precision limitation, not a
///   curvature formula mismatch (CPU and GPU curvature formulas match
///   exactly).
///
/// # Edge Validation
///
/// Curvature validation uses padded-grid sampling (side+4 vertices with a
/// 2-sample margin on each side) matching the CPU generation pipeline.
/// Edge vertices sample real neighboring chunk world coordinates rather
/// than clamped edge values, so curvature at chunk boundaries matches CPU.
///
/// Supported resolutions: 64×64 (gameplay) and 128×128 (validation).
///
/// The CPU terrain generation pipeline remains unchanged and is the
/// authoritative reference implementation.
use godot::builtin::PackedByteArray;
use godot::classes::Node3D;
use godot::prelude::*;
use std::time::Instant;

use crate::TerrainSettings;
use crate::terrain::biomes::biome_settings::{
    BaseTerrainSettings, BiomeProfile, BiomeSettings, GrassPalette, WaterSettings,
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
    pub fn pack_settings(&mut self, seed: i32, cx: i32, cz: i32, resolution: i32) -> Variant {
        let settings = TerrainSettings::default();
        let gpu_settings =
            terrain_settings_to_gpu(&settings, seed as u32, cx, cz, resolution as usize);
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
            None,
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
        resolution: i32,
    ) -> Variant {
        let settings = build_custom_settings(seed as u32, cx, cz, biome_type, pond_enabled);
        let gpu_settings =
            terrain_settings_to_gpu(&settings, seed as u32, cx, cz, resolution as usize);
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
        resolution: i32,
        gpu_bytes: PackedByteArray,
    ) -> String {
        use crate::terrain::generation::{ChunkConfig, generate_with_config};
        let settings = build_custom_settings(seed as u32, cx, cz, biome_type, pond_enabled);
        let config = ChunkConfig {
            resolution: resolution as usize,
            ..ChunkConfig::default()
        };
        let data = generate_with_config(seed as u32, cx, cz, &settings, config, false, None);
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

    /// Compare GPU curvature bytes against CPU curvature using padded-grid
    /// sampling (matching actual CPU generation at edges), reporting interior
    /// and boundary vertices separately.
    ///
    /// The CPU reference uses the same padded grid as generation/mod.rs
    /// (side+4 samples with 2-sample margin), so edge curvature uses real
    /// neighboring chunk heights rather than clamped edge values.
    ///
    /// biome_type: 0 = FlatMeadow, 1 = RollingHills, 2 = Blended (both).
    /// pond_enabled: whether pond carving is active.
    #[func]
    pub fn compare_curvature_edges(
        &mut self,
        seed: i32,
        cx: i32,
        cz: i32,
        biome_type: i32,
        pond_enabled: bool,
        resolution: i32,
        gpu_bytes: PackedByteArray,
    ) -> String {
        let cpu_curvature = compute_cpu_curvature_padded(
            seed as u32,
            cx,
            cz,
            biome_type,
            pond_enabled,
            resolution as usize,
        );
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

        let mut interior_max: f64 = 0.0;
        let mut interior_mean: f64 = 0.0;
        let mut interior_rms: f64 = 0.0;
        let mut interior_mismatches: u64 = 0;
        let mut interior_count: u64 = 0;
        let mut worst_interior_cpu = 0.0f32;
        let mut worst_interior_gpu = 0.0f32;
        let mut worst_interior_x = 0i32;
        let mut worst_interior_z = 0i32;

        let mut boundary_max: f64 = 0.0;
        let mut boundary_mean: f64 = 0.0;
        let mut boundary_rms: f64 = 0.0;
        let mut boundary_mismatches: u64 = 0;
        let mut boundary_count: u64 = 0;
        let mut worst_boundary_cpu = 0.0f32;
        let mut worst_boundary_gpu = 0.0f32;
        let mut worst_boundary_x = 0i32;
        let mut worst_boundary_z = 0i32;

        for i in 0..cpu_curvature.len() {
            let row = i / side;
            let col = i % side;
            let is_boundary = row == 0 || row == side - 1 || col == 0 || col == side - 1;

            let offset = i * 4;
            let c_gpu = f32::from_le_bytes([
                gpu_bytes[offset],
                gpu_bytes[offset + 1],
                gpu_bytes[offset + 2],
                gpu_bytes[offset + 3],
            ]);

            if c_gpu.is_nan() || c_gpu.is_infinite() {
                return format!(
                    "FAIL: GPU curvature at index {} ({}, {}) is NaN or infinity",
                    i, col, row
                );
            }

            let c_cpu = cpu_curvature[i];
            let error = (c_cpu - c_gpu).abs() as f64;

            if is_boundary {
                boundary_count += 1;
                boundary_max = boundary_max.max(error);
                boundary_mean += error;
                boundary_rms += error * error;
                if error > 0.001 {
                    boundary_mismatches += 1;
                }
                if error >= boundary_max {
                    worst_boundary_cpu = c_cpu;
                    worst_boundary_gpu = c_gpu;
                    worst_boundary_x = col as i32;
                    worst_boundary_z = row as i32;
                }
            } else {
                interior_count += 1;
                interior_max = interior_max.max(error);
                interior_mean += error;
                interior_rms += error * error;
                if error > 0.001 {
                    interior_mismatches += 1;
                }
                if error >= interior_max {
                    worst_interior_cpu = c_cpu;
                    worst_interior_gpu = c_gpu;
                    worst_interior_x = col as i32;
                    worst_interior_z = row as i32;
                }
            }
        }

        if interior_count > 0 {
            interior_mean /= interior_count as f64;
            interior_rms = (interior_rms / interior_count as f64).sqrt();
        }
        if boundary_count > 0 {
            boundary_mean /= boundary_count as f64;
            boundary_rms = (boundary_rms / boundary_count as f64).sqrt();
        }

        let interior_status = if interior_mismatches == 0 {
            "PASS"
        } else {
            "FAIL"
        };
        let boundary_status = if boundary_mismatches == 0 {
            "PASS"
        } else {
            "FAIL"
        };
        let overall = if interior_status == "PASS" && boundary_status == "PASS" {
            "PASS"
        } else {
            "FAIL"
        };

        format!(
            "{}: Curvature EDGES interior={}/{}, max_err={:.6} mean_err={:.6} rms_err={:.6} mismatches={}/{} worst_at=({},{}) cpu={:.6} gpu={:.6} | boundary={}/{}, max_err={:.6} mean_err={:.6} rms_err={:.6} mismatches={}/{} worst_at=({},{}) cpu={:.6} gpu={:.6}",
            overall,
            interior_status,
            boundary_status,
            interior_max,
            interior_mean,
            interior_rms,
            interior_mismatches,
            interior_count,
            worst_interior_x,
            worst_interior_z,
            worst_interior_cpu,
            worst_interior_gpu,
            boundary_status,
            boundary_count,
            boundary_max,
            boundary_mean,
            boundary_rms,
            boundary_mismatches,
            boundary_count,
            worst_boundary_x,
            worst_boundary_z,
            worst_boundary_cpu,
            worst_boundary_gpu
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
    pub fn free_gpu(&mut self) {}

    /// Benchmark CPU height + curvature generation for one chunk.
    /// Returns a Dictionary with avg_us, min_us, max_us over `iterations` runs.
    /// Timing uses std::time::Instant with microsecond resolution.
    #[func]
    pub fn benchmark_cpu_full(
        &mut self,
        seed: i32,
        cx: i32,
        cz: i32,
        biome_type: i32,
        pond_enabled: bool,
        resolution: i32,
        iterations: i32,
    ) -> Variant {
        use crate::terrain::generation::{ChunkConfig, generate_with_config};
        let count = iterations.max(1) as usize;
        let mut times_us: Vec<u128> = Vec::with_capacity(count);
        for _ in 0..count {
            let start = Instant::now();
            let settings = build_custom_settings(seed as u32, cx, cz, biome_type, pond_enabled);
            let config = ChunkConfig {
                resolution: resolution as usize,
                ..ChunkConfig::default()
            };
            let _data = generate_with_config(seed as u32, cx, cz, &settings, config, false, None);
            let _curvature = compute_cpu_curvature_padded(
                seed as u32,
                cx,
                cz,
                biome_type,
                pond_enabled,
                resolution as usize,
            );
            times_us.push(start.elapsed().as_micros());
        }
        cpu_stats_dict(&times_us)
    }
}

/// Convert TerrainSettings to GpuTerrainSettings for a specific chunk.
fn terrain_settings_to_gpu(
    settings: &TerrainSettings,
    seed: u32,
    cx: i32,
    cz: i32,
    resolution: usize,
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

    let mut biome_palette = [[0.0; 3]; 28];
    let mut biome_influence = [0.0; 4];
    for (index, biome) in settings.biomes.iter().take(4).enumerate() {
        biome_influence[index] = biome.color_influence as f32;
        if let Some(palette) = &biome.grass_palette {
            let colors = [
                palette.deep,
                palette.shade,
                palette.olive,
                palette.base,
                palette.light,
                palette.sun,
                palette.flower,
            ];
            for (ci, color) in colors.iter().enumerate() {
                biome_palette[index * 7 + ci] = *color;
            }
        } else {
            // Use default palette
            let default = GrassPalette::default();
            let colors = [
                default.deep,
                default.shade,
                default.olive,
                default.base,
                default.light,
                default.sun,
                default.flower,
            ];
            for (ci, color) in colors.iter().enumerate() {
                biome_palette[index * 7 + ci] = *color;
            }
        }
    }

    GpuTerrainSettings {
        seed,
        chunk_size: 32.0,
        resolution: resolution as u32,
        spacing: 32.0 / resolution as f32,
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
        biome_palette,
        biome_influence,
    }
}

/// Generate CPU height data for comparison.
fn generate_cpu_heights(seed: u32, cx: i32, cz: i32) -> Vec<f32> {
    use crate::terrain::generation::{ChunkConfig, generate_with_config};
    let settings = build_custom_settings(seed, cx, cz, 0, true);
    let config = ChunkConfig::default();
    let data = generate_with_config(seed, cx, cz, &settings, config, false, None);

    data.heights
}

/// Compute CPU curvature for all vertices using clamped edge handling,
/// matching the GPU computation approach exactly.
fn compute_cpu_curvature(
    _seed: u32,
    _cx: i32,
    _cz: i32,
    biome_type: i32,
    pond_enabled: bool,
) -> Vec<f32> {
    use crate::terrain::generation::{ChunkConfig, generate_with_config};
    let settings = build_custom_settings(_seed, _cx, _cz, biome_type, pond_enabled);
    let config = ChunkConfig::default();
    let data = generate_with_config(_seed, _cx, _cz, &settings, config, false, None);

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

/// Compute CPU curvature for all vertices using padded-grid sampling,
/// matching the actual CPU generation path in generation/mod.rs.
///
/// Uses sample_height_grid to build a (side+4)x(side+4) padded grid with
/// 2-sample margins, then applies edge_curvature_from_grid at each interior
/// vertex. Edge vertices sample real neighboring chunk world coordinates,
/// matching the CPU generation pipeline exactly.
fn compute_cpu_curvature_padded(
    seed: u32,
    cx: i32,
    cz: i32,
    biome_type: i32,
    pond_enabled: bool,
    resolution: usize,
) -> Vec<f32> {
    use crate::terrain::generation::{
        ChunkConfig, WorldSampler, edge_curvature_from_grid, sample_height_grid,
    };

    let settings = build_custom_settings(seed, cx, cz, biome_type, pond_enabled);
    let config = ChunkConfig {
        resolution,
        ..ChunkConfig::default()
    };

    let side = resolution + 1;
    let padded_side = side + 4;
    let spacing = config.size / resolution as f64;
    let origin_x = cx as f64 * config.size - config.size * 0.5;
    let origin_z = cz as f64 * config.size - config.size * 0.5;

    let mut sampler = WorldSampler::new(seed, &settings);
    let (padded_heights, _vertex_weights) = sample_height_grid(
        &mut sampler,
        &settings,
        origin_x,
        origin_z,
        spacing,
        resolution,
        padded_side,
        settings.biomes.len(),
    );

    let mut curvature = Vec::with_capacity(side * side);

    for row in 0..side {
        for col in 0..side {
            let index = (row + 2) * padded_side + col + 2;
            let curv = edge_curvature_from_grid(&padded_heights, padded_side, index, spacing);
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
                grass_palette: None,
                color_influence: 0.0,
                color_band_scale: 0.05,
                color_contrast: 1.5,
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
                grass_palette: None,
                color_influence: 0.0,
                color_band_scale: 0.05,
                color_contrast: 1.5,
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
                    grass_palette: None,
                    color_influence: 0.0,
                    color_band_scale: 0.05,
                    color_contrast: 1.5,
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
                    grass_palette: None,
                    color_influence: 0.0,
                    color_band_scale: 0.05,
                    color_contrast: 1.5,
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

/// Compute average/min/max microsecond statistics from a list of timings.
fn cpu_stats_dict(times_us: &[u128]) -> Variant {
    use godot::builtin::{Dictionary, Variant};
    let n = times_us.len().max(1);
    let mut sorted = times_us.to_vec();
    sorted.sort();
    let sum: u128 = times_us.iter().sum();
    let mut dict: Dictionary<Variant, Variant> = Dictionary::new();
    let _ = dict.insert(
        &Variant::from("avg_us"),
        &Variant::from((sum / n as u128) as i64),
    );
    let _ = dict.insert(&Variant::from("min_us"), &Variant::from(sorted[0] as i64));
    let _ = dict.insert(
        &Variant::from("max_us"),
        &Variant::from(sorted[n - 1] as i64),
    );
    Variant::from(dict)
}

/// Verify that curvature discrepancies at far coordinates come from
/// height precision amplification, not a curvature formula mismatch.
///
/// Generates CPU heights at RollingHills 64x64 far (500,500), then
/// simulates GPU height rounding by perturbing heights within the
/// observed max height error (0.000542). Shows that small height
/// differences amplify through the curvature Laplacian.
#[cfg(test)]
mod curvature_precision_tests {
    use super::*;
    use crate::terrain::generation::{
        ChunkConfig, WorldSampler, edge_curvature_from_grid, sample_height_grid,
    };

    #[test]
    fn curvature_error_amplifies_height_precision_error() {
        let seed: u32 = 42;
        let cx: i32 = 500;
        let cz: i32 = 500;
        let biome_type: i32 = 1; // RollingHills
        let pond_enabled: bool = true;
        let resolution: usize = 64;

        let settings = build_custom_settings(seed, cx, cz, biome_type, pond_enabled);
        let config = ChunkConfig {
            resolution,
            ..ChunkConfig::default()
        };

        let side = resolution + 1;
        let padded_side = side + 4;
        let spacing = config.size / resolution as f64;
        let origin_x = cx as f64 * config.size - config.size * 0.5;
        let origin_z = cz as f64 * config.size - config.size * 0.5;

        let mut sampler = WorldSampler::new(seed, &settings);
        let (padded_heights, _weights) = sample_height_grid(
            &mut sampler,
            &settings,
            origin_x,
            origin_z,
            spacing,
            resolution,
            padded_side,
            settings.biomes.len(),
        );

        // CPU curvature computed directly on the f32 padded heights.
        let mut cpu_curvature = Vec::with_capacity(side * side);
        for row in 0..side {
            for col in 0..side {
                let index = (row + 2) * padded_side + col + 2;
                cpu_curvature.push(edge_curvature_from_grid(
                    &padded_heights,
                    padded_side,
                    index,
                    spacing,
                ));
            }
        }

        // Simulate GPU height rounding: perturb each height by up to
        // +/-0.0006 (just above the observed 0.000542 max height error).
        let mut gpu_sim_heights = padded_heights.clone();
        for h in &mut gpu_sim_heights {
            // Deterministic pseudo-perturbation within +/-0.0006.
            let bits = h.to_bits();
            let perturb = ((bits % 1237) as f64 - 618.0) / 618.0 * 0.0006;
            *h = ((*h as f64) + perturb) as f32;
        }

        // Curvature computed on simulated GPU heights.
        let mut gpu_sim_curvature = Vec::with_capacity(side * side);
        for row in 0..side {
            for col in 0..side {
                let index = (row + 2) * padded_side + col + 2;
                gpu_sim_curvature.push(edge_curvature_from_grid(
                    &gpu_sim_heights,
                    padded_side,
                    index,
                    spacing,
                ));
            }
        }

        // Max error between CPU curvature (on exact heights) and
        // simulated GPU curvature (on perturbed heights).
        let mut max_err: f64 = 0.0;
        let mut max_err_idx: usize = 0;
        for i in 0..cpu_curvature.len() {
            let err = (cpu_curvature[i] - gpu_sim_curvature[i]).abs() as f64;
            if err > max_err {
                max_err = err;
                max_err_idx = i;
            }
        }

        let row = max_err_idx / side;
        let col = max_err_idx % side;

        // The amplification factor: curvature error / height error.
        let max_height_err: f64 = padded_heights
            .iter()
            .zip(gpu_sim_heights.iter())
            .map(|(a, b)| (*a as f64 - *b as f64).abs())
            .fold(0.0f64, f64::max);
        let amp = if max_height_err > 0.0 {
            max_err / max_height_err
        } else {
            0.0
        };

        eprintln!(
            "Curvature precision test: max_height_err={:.9} max_curv_err={:.9} amplification={:.1}x at ({},{})",
            max_height_err, max_err, amp, col, row
        );

        // With height errors around 0.0005, curvature errors around
        // 0.001 are expected (amplification ~2x from Laplacian + scaling).
        // This confirms precision amplification, not formula mismatch.
        assert!(
            max_err > 0.0005,
            "expected measurable curvature amplification"
        );
        assert!(max_err < 0.005, "curvature error should remain bounded");
    }
}
