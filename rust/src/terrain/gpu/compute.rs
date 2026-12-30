//! GPU terrain height generation compute shader.
//! Step 2: Height-only compute shader foundation.
//! Ports CPU terrain height generation (sampler.rs, biome generators,
//! pond carving) to GPU compute using RenderingDevice.
//!
//! NOTE: In godot-rust 0.5.5, RenderingDevice is in the special-cases list
//! and its methods are NOT accessible through Variant::call() from Rust.
//! All GPU operations (pipeline creation, buffer/upload, dispatch, readback)
//! must be performed from GDScript. This module provides:
//!   - GpuTerrainSettings struct (mirrors GLSL uniform block)
//!   - pack_std140_settings() (correct std140 byte packing)
//!   - GpuTerrain struct (reference implementation, not callable from GDScript)
//!   - std140 layout unit tests

/// Error type for GPU terrain operations.
#[derive(Debug)]
#[allow(dead_code)]
pub enum GpuError {
    RenderingDeviceUnavailable,
    ShaderCreationFailed(String),
    PipelineCreationFailed(String),
    BufferCreationFailed(String),
    TextureCreationFailed(String),
    DispatchFailed(String),
    ReadbackFailed(String),
    NotInitialized,
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::RenderingDeviceUnavailable => write!(f, "RenderingDevice unavailable"),
            GpuError::ShaderCreationFailed(s) => write!(f, "Shader creation failed: {s}"),
            GpuError::PipelineCreationFailed(s) => write!(f, "Pipeline creation failed: {s}"),
            GpuError::BufferCreationFailed(s) => write!(f, "Buffer creation failed: {s}"),
            GpuError::TextureCreationFailed(s) => write!(f, "Texture creation failed: {s}"),
            GpuError::DispatchFailed(s) => write!(f, "Dispatch failed: {s}"),
            GpuError::ReadbackFailed(s) => write!(f, "Readback failed: {s}"),
            GpuError::NotInitialized => write!(f, "GpuTerrain not initialized"),
        }
    }
}

impl std::error::Error for GpuError {}

/// Binding points must match terrain_height.glsl.
#[allow(dead_code)]
pub const BIND_PERMUTATION: i64 = 0;
#[allow(dead_code)]
pub const BIND_SETTINGS: i64 = 1;
#[allow(dead_code)]
pub const BIND_HEIGHT: i64 = 2;
#[allow(dead_code)]
pub const BIND_CURVATURE: i64 = 3;
#[allow(dead_code)]
pub const BIND_SHADOW: i64 = 4;

/// Godot RenderingDevice enum values (Godot 4.x).
#[allow(dead_code)]
pub const TEX_FORMAT_R32F: i64 = 12;
#[allow(dead_code)]
pub const TEX_FLAG_CAN_COPY: i64 = 1;
#[allow(dead_code)]
pub const TEX_FLAG_CAN_UPDATE: i64 = 2;
#[allow(dead_code)]
pub const TEX_USAGE_STORAGE_BIT: i64 = 1;

/// Settings uploaded to the GPU uniform buffer (std140 layout).
/// Must match the `TerrainSettings` uniform block in terrain_height.glsl.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GpuTerrainSettings {
    pub seed: u32,
    pub chunk_size: f32,
    pub resolution: u32,
    pub spacing: f32,
    pub origin_x: f32,
    pub origin_z: f32,
    pub base_elevation: f32,
    pub base_elevation_variation: f32,
    pub base_noise_scale: f32,
    pub water_level: f32,
    pub pond_enabled: f32,
    pub pond_warp_strength: f32,
    pub pond_warp_scale: f32,
    pub pond_depth: f32,
    pub pond_cell_size: f32,
    pub pond_radius: f32,
    pub pond_center_jitter: f32,
    pub pond_density: f32,
    pub biome_count: i32,
    // Per-biome settings (4 biomes max)
    pub biome_threshold_min: [f32; 4],
    pub biome_threshold_max: [f32; 4],
    pub biome_blend_width: [f32; 4],
    pub biome_height_influence: [f32; 4],
    pub biome_profile: [i32; 4],
    // FlatMeadow settings
    pub fm_base_height: f32,
    pub fm_broad_variation_strength: f32,
    pub fm_medium_variation_strength: f32,
    pub fm_fine_variation_strength: f32,
    pub fm_plateau_influence: f32,
    pub fm_plateau_softness: f32,
    pub fm_terrain_height_scale: f32,
    pub fm_noise_scale: f32,
    pub fm_golden_coverage: f32,
    // RollingHills settings
    pub rh_base_height: f32,
    pub rh_base_width: f32,
    pub rh_hill_height: f32,
    pub rh_hill_frequency: f32,
    /// Precomputed WORLD_SCALE * hill_frequency / base_width as f32,
    /// computed in f64 on Rust for correct rounding.
    pub rh_effective_frequency: f32,
    pub rh_smoothness: f32,
    pub rh_fine_variation_strength: f32,
    pub rh_terrain_height_scale: f32,
    pub rh_noise_scale: f32,
    pub _pad0: f32,
    pub _pad1: f32,
    pub _pad2: f32,
    // Per-biome grass palettes: 4 biomes × 7 colors = 28 vec3 (std140 stride 16 per vec3)
    pub biome_palette: [[f32; 3]; 28],
    // Per-biome color influence (0.0 = default palette only, 1.0 = biome palette only)
    pub biome_influence: [f32; 4],
}

impl Default for GpuTerrainSettings {
    fn default() -> Self {
        Self {
            seed: 42,
            chunk_size: 32.0,
            resolution: 128,
            spacing: 0.25,
            origin_x: 0.0,
            origin_z: 0.0,
            base_elevation: 0.75,
            base_elevation_variation: 0.0,
            base_noise_scale: 0.01,
            water_level: 0.3,
            pond_enabled: 1.0,
            pond_warp_strength: 1.2,
            pond_warp_scale: 0.2,
            pond_depth: 0.35,
            pond_cell_size: 14.0,
            pond_radius: 0.25,
            pond_center_jitter: 0.5,
            pond_density: 0.35,
            biome_count: 1,
            biome_threshold_min: [0.0; 4],
            biome_threshold_max: [1.0; 4],
            biome_blend_width: [0.1; 4],
            biome_height_influence: [1.0; 4],
            biome_profile: [0, 0, 0, 0],
            fm_base_height: 5.0,
            fm_broad_variation_strength: 0.48,
            fm_medium_variation_strength: 0.10,
            fm_fine_variation_strength: 0.025,
            fm_plateau_influence: 0.06,
            fm_plateau_softness: 0.48,
            fm_terrain_height_scale: 1.0,
            fm_noise_scale: 1.0,
            fm_golden_coverage: 1.0,
            rh_base_height: 5.0,
            rh_base_width: 1.0,
            rh_hill_height: 4.0,
            rh_hill_frequency: 0.005,
            rh_effective_frequency: 0.05,
            rh_smoothness: 0.8,
            rh_fine_variation_strength: 0.25,
            rh_terrain_height_scale: 1.2,
            rh_noise_scale: 1.0,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
            biome_palette: [[0.0; 3]; 28],
            biome_influence: [0.0; 4],
        }
    }
}

/// Convert struct to bytes (little-endian).
#[allow(dead_code)]
fn to_le_bytes<T: Copy>(val: T) -> Vec<u8> {
    let size = std::mem::size_of::<T>();
    let bytes = unsafe { std::slice::from_raw_parts(&val as *const T as *const u8, size) };
    bytes.to_vec()
}

/// Size in bytes of the std140-packed settings uniform buffer.
/// Layout:
///   Offset 0-479:   Original settings (480 bytes)
///   Offset 480-927: biome_palette[28] (28 × 16 bytes = 448 bytes)
///   Offset 928-991: biome_influence[4] (4 × 16 bytes = 64 bytes)
///   Total: 992 bytes
pub fn std140_settings_size() -> usize {
    992
}

/// Pack GpuTerrainSettings into std140 layout byte array.
/// Matches the `TerrainSettings` uniform block in terrain_height.glsl.
pub fn pack_std140_settings(settings: &GpuTerrainSettings) -> Vec<u8> {
    let mut buf = Vec::with_capacity(std140_settings_size());

    macro_rules! write_f32 {
        ($v:expr) => {
            buf.extend_from_slice(&($v as f32).to_le_bytes());
        };
    }
    macro_rules! write_u32 {
        ($v:expr) => {
            buf.extend_from_slice(&($v as u32).to_le_bytes());
        };
    }
    macro_rules! write_i32 {
        ($v:expr) => {
            buf.extend_from_slice(&($v as i32).to_le_bytes());
        };
    }
    macro_rules! pad_to_16 {
        () => {
            while buf.len() % 16 != 0 {
                buf.push(0);
            }
        };
    }

    // Scalars (offsets 0-75, 19 values * 4 bytes = 76 bytes)
    write_u32!(settings.seed);
    write_f32!(settings.chunk_size);
    write_u32!(settings.resolution);
    write_f32!(settings.spacing);
    write_f32!(settings.origin_x);
    write_f32!(settings.origin_z);
    write_f32!(settings.base_elevation);
    write_f32!(settings.base_elevation_variation);
    write_f32!(settings.base_noise_scale);
    write_f32!(settings.water_level);
    write_f32!(settings.pond_enabled);
    write_f32!(settings.pond_warp_strength);
    write_f32!(settings.pond_warp_scale);
    write_f32!(settings.pond_depth);
    write_f32!(settings.pond_cell_size);
    write_f32!(settings.pond_radius);
    write_f32!(settings.pond_center_jitter);
    write_f32!(settings.pond_density);
    write_i32!(settings.biome_count);

    // Pad to 16-byte boundary before first array (offset 76 -> 80)
    pad_to_16!();

    // Float arrays: each element has 16-byte stride in std140
    macro_rules! write_float_array {
        ($arr:expr) => {
            for &v in $arr.iter() {
                write_f32!(v);
                for _ in 0..12 {
                    buf.push(0);
                }
            }
        };
    }
    write_float_array!(&settings.biome_threshold_min);
    write_float_array!(&settings.biome_threshold_max);
    write_float_array!(&settings.biome_blend_width);
    write_float_array!(&settings.biome_height_influence);

    // biome_profile: [i32; 4] - array of int, stride 16
    for &v in settings.biome_profile.iter() {
        write_i32!(v);
        for _ in 0..12 {
            buf.push(0);
        }
    }

    // FlatMeadow scalars
    write_f32!(settings.fm_base_height);
    write_f32!(settings.fm_broad_variation_strength);
    write_f32!(settings.fm_medium_variation_strength);
    write_f32!(settings.fm_fine_variation_strength);
    write_f32!(settings.fm_plateau_influence);
    write_f32!(settings.fm_plateau_softness);
    write_f32!(settings.fm_terrain_height_scale);
    write_f32!(settings.fm_noise_scale);
    write_f32!(settings.fm_golden_coverage);

    // RollingHills scalars
    write_f32!(settings.rh_base_height);
    write_f32!(settings.rh_base_width);
    write_f32!(settings.rh_hill_height);
    write_f32!(settings.rh_hill_frequency);
    write_f32!(settings.rh_effective_frequency);
    write_f32!(settings.rh_smoothness);
    write_f32!(settings.rh_fine_variation_strength);
    write_f32!(settings.rh_terrain_height_scale);
    write_f32!(settings.rh_noise_scale);

    // biome_palette: 28 vec3 (4 biomes × 7 colors), each with 16-byte stride
    for &color in settings.biome_palette.iter() {
        write_f32!(color[0]);
        write_f32!(color[1]);
        write_f32!(color[2]);
        for _ in 0..4 {
            buf.push(0);
        }
    }

    // biome_influence: 4 floats, each with 16-byte stride
    for &v in settings.biome_influence.iter() {
        write_f32!(v);
        for _ in 0..12 {
            buf.push(0);
        }
    }

    // Pad to 16-byte boundary at end
    pad_to_16!();

    buf
}

/// Generate the ValueNoise2 permutation table for a given seed.
/// Mirrors ValueNoise2::new(seed) in noise.rs exactly.
/// GDScript uploads this to the GPU storage buffer.
pub fn generate_permutation_table(seed: u32) -> Vec<u8> {
    let mut permutation = [0_u8; 512];
    for (index, value) in permutation.iter_mut().take(256).enumerate() {
        *value = index as u8;
    }
    let effective_seed = if seed == 0 { 1 } else { seed };
    let mut state = effective_seed.wrapping_mul(7919).wrapping_add(13);
    for index in (1..256).rev() {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let swap_index = ((state as f64 / 4_294_967_296.0) * (index + 1) as f64) as usize;
        permutation.swap(index, swap_index);
    }
    for index in 0..256 {
        permutation[index + 256] = permutation[index];
    }
    permutation
        .iter()
        .flat_map(|value| (*value as u32).to_le_bytes())
        .collect()
}

#[cfg(test)]
mod std140_tests {
    use super::*;

    #[test]
    fn std140_settings_size_matches_expected() {
        assert_eq!(std140_settings_size(), 992);
    }

    #[test]
    fn pack_std140_settings_produces_correct_size() {
        let settings = GpuTerrainSettings::default();
        let bytes = pack_std140_settings(&settings);
        assert_eq!(
            bytes.len(),
            992,
            "packed settings must be exactly 992 bytes"
        );
    }

    #[test]
    fn pack_std140_settings_field_offsets() {
        let settings = GpuTerrainSettings {
            seed: 0xDEADBEEF,
            chunk_size: 1.0,
            resolution: 2,
            spacing: 3.0,
            origin_x: 4.0,
            origin_z: 5.0,
            base_elevation: 6.0,
            base_elevation_variation: 7.0,
            base_noise_scale: 8.0,
            water_level: 9.0,
            pond_enabled: 10.0,
            pond_warp_strength: 11.0,
            pond_warp_scale: 12.0,
            pond_depth: 13.0,
            pond_cell_size: 14.0,
            pond_radius: 15.0,
            pond_center_jitter: 16.0,
            pond_density: 17.0,
            biome_count: 18,
            biome_threshold_min: [19.0, 20.0, 21.0, 22.0],
            biome_threshold_max: [23.0, 24.0, 25.0, 26.0],
            biome_blend_width: [27.0, 28.0, 29.0, 30.0],
            biome_height_influence: [31.0, 32.0, 33.0, 34.0],
            biome_profile: [35, 36, 37, 38],
            fm_base_height: 39.0,
            fm_broad_variation_strength: 40.0,
            fm_medium_variation_strength: 41.0,
            fm_fine_variation_strength: 42.0,
            fm_plateau_influence: 43.0,
            fm_plateau_softness: 44.0,
            fm_terrain_height_scale: 45.0,
            fm_noise_scale: 46.0,
            fm_golden_coverage: 47.0,
            rh_base_height: 48.0,
            rh_base_width: 49.0,
            rh_hill_height: 50.0,
            rh_hill_frequency: 51.0,
            rh_effective_frequency: 51.5,
            rh_smoothness: 52.0,
            rh_fine_variation_strength: 53.0,
            rh_terrain_height_scale: 54.0,
            rh_noise_scale: 55.0,
            _pad0: 56.0,
            _pad1: 57.0,
            _pad2: 58.0,
            biome_palette: [[60.0, 61.0, 62.0]; 28],
            biome_influence: [63.0, 64.0, 65.0, 66.0],
        };
        let bytes = pack_std140_settings(&settings);

        let seed = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        assert_eq!(seed, 0xDEADBEEF, "seed at offset 0");

        let biome_count = i32::from_le_bytes([bytes[72], bytes[73], bytes[74], bytes[75]]);
        assert_eq!(biome_count, 18, "biome_count at offset 72");

        assert_eq!(bytes[76], 0, "padding byte at offset 76");
        assert_eq!(bytes[77], 0, "padding byte at offset 77");
        assert_eq!(bytes[78], 0, "padding byte at offset 78");
        assert_eq!(bytes[79], 0, "padding byte at offset 79");

        let btm0 = f32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]);
        assert!(
            (btm0 - 19.0).abs() < f32::EPSILON,
            "biome_threshold_min[0] at offset 80"
        );

        let btm1 = f32::from_le_bytes([bytes[96], bytes[97], bytes[98], bytes[99]]);
        assert!(
            (btm1 - 20.0).abs() < f32::EPSILON,
            "biome_threshold_min[1] at offset 96"
        );

        let bp0 = i32::from_le_bytes([bytes[336], bytes[337], bytes[338], bytes[339]]);
        assert_eq!(bp0, 35, "biome_profile[0] at offset 336");

        let fm0 = f32::from_le_bytes([bytes[400], bytes[401], bytes[402], bytes[403]]);
        assert!(
            (fm0 - 39.0).abs() < f32::EPSILON,
            "fm_base_height at offset 400"
        );

        let rh0 = f32::from_le_bytes([bytes[436], bytes[437], bytes[438], bytes[439]]);
        assert!(
            (rh0 - 48.0).abs() < f32::EPSILON,
            "rh_base_height at offset 436"
        );

        assert_eq!(bytes.len(), 992);
    }

    #[test]
    fn default_settings_pack_roundtrip() {
        let settings = GpuTerrainSettings::default();
        let bytes = pack_std140_settings(&settings);

        let seed = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        assert_eq!(seed, 42);

        let biome_count = i32::from_le_bytes([bytes[72], bytes[73], bytes[74], bytes[75]]);
        assert_eq!(biome_count, 1);

        let btm0 = f32::from_le_bytes([bytes[144], bytes[145], bytes[146], bytes[147]]);
        assert!((btm0 - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn permutation_table_uses_std430_uint_entries() {
        let packed = generate_permutation_table(42);
        assert_eq!(packed.len(), 512 * 4);
        for index in 0..512 {
            let value = u32::from_le_bytes(
                packed[index * 4..index * 4 + 4]
                    .try_into()
                    .expect("four-byte permutation entry"),
            );
            assert!(value <= 255);
        }
    }
}

/// Reference GpuTerrain struct — not instantiable from GDScript in godot-rust 0.5.5
/// because RenderingDevice methods are not accessible through Variant::call().
/// All GPU operations must be performed from GDScript.
#[allow(dead_code)]
pub struct GpuTerrain {
    _initialized: bool,
}

impl GpuTerrain {
    #[allow(dead_code)]
    pub fn new() -> Result<Self, GpuError> {
        Err(GpuError::RenderingDeviceUnavailable)
    }
}

impl Default for GpuTerrain {
    fn default() -> Self {
        Self {
            _initialized: false,
        }
    }
}
