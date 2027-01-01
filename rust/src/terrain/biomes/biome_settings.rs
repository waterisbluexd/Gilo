use std::hash::{Hash, Hasher};

use super::{
    flat_meadow::settings::FlatMeadowSettings, rolling_hills::settings::RollingHillSettings,
};

#[derive(Clone, Copy, Debug)]
pub struct GrassPalette {
    pub deep: [f32; 3],
    pub shade: [f32; 3],
    pub olive: [f32; 3],
    pub base: [f32; 3],
    pub light: [f32; 3],
    pub sun: [f32; 3],
    pub flower: [f32; 3],
}

impl Default for GrassPalette {
    fn default() -> Self {
        Self {
            deep: [0.427, 0.459, 0.192],
            shade: [0.502, 0.561, 0.200],
            olive: [0.565, 0.596, 0.137],
            base: [0.647, 0.639, 0.110],
            light: [0.745, 0.698, 0.188],
            sun: [0.827, 0.773, 0.267],
            flower: [0.914, 0.890, 0.690],
        }
    }
}

impl GrassPalette {
    pub fn hash<H: Hasher>(self, state: &mut H) {
        for color in [
            self.deep,
            self.shade,
            self.olive,
            self.base,
            self.light,
            self.sun,
            self.flower,
        ] {
            for channel in color {
                channel.to_bits().hash(state);
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BiomeAppearance {
    pub ground_strength: f32,
    pub grass_variation_strength: f32,
    pub sunlit_strength: f32,
    pub shade_strength: f32,
    pub color_band_scale: f32,
    pub color_contrast: f32,
}

impl Default for BiomeAppearance {
    fn default() -> Self {
        Self {
            ground_strength: 1.0,
            grass_variation_strength: 1.0,
            sunlit_strength: 0.0,
            shade_strength: 1.0,
            color_band_scale: 0.05,
            color_contrast: 1.5,
        }
    }
}

impl BiomeAppearance {
    pub fn hash<H: Hasher>(self, state: &mut H) {
        for strength in [
            self.ground_strength,
            self.grass_variation_strength,
            self.sunlit_strength,
            self.shade_strength,
        ] {
            strength.to_bits().hash(state);
        }
        self.color_band_scale.to_bits().hash(state);
        self.color_contrast.to_bits().hash(state);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub struct BiomeFields {
    pub elevation: f64,
    pub erosion: f64,
    pub temperature: f64,
    pub humidity: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct BaseTerrainSettings {
    pub elevation: f64,
    pub elevation_variation: f64,
    pub noise_scale: f64,
}

impl Default for BaseTerrainSettings {
    fn default() -> Self {
        Self {
            elevation: 0.75,
            elevation_variation: 0.0,
            noise_scale: 0.01,
        }
    }
}

impl BaseTerrainSettings {
    pub fn sanitized(self) -> Self {
        Self {
            elevation: self.elevation.clamp(-100.0, 100.0),
            elevation_variation: self.elevation_variation.clamp(0.0, 100.0),
            noise_scale: self.noise_scale.clamp(0.0001, 1.0),
        }
    }

    pub fn hash<H: Hasher>(self, state: &mut H) {
        let value = self.sanitized();
        value.elevation.to_bits().hash(state);
        value.elevation_variation.to_bits().hash(state);
        value.noise_scale.to_bits().hash(state);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterSettings {
    pub enabled: bool,
    pub water_level: f64,
    // Pond
    pub pond_enabled: bool,
    pub pond_warp_strength: f64,
    pub pond_warp_scale: f64,
    pub pond_depth: f64,
    pub pond_cell_size: f64,
    pub pond_radius: f64,
    pub pond_center_jitter: f64,
    pub pond_density: f64,
}

impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            water_level: 0.3,
            pond_enabled: true,
            pond_warp_strength: 1.2,
            pond_warp_scale: 0.2,
            pond_depth: 0.35,
            pond_cell_size: 14.0,
            pond_radius: 0.25,
            pond_center_jitter: 0.5,
            pond_density: 0.35,
        }
    }
}

impl WaterSettings {
    pub fn sanitized(mut self) -> Self {
        if !self.water_level.is_finite() {
            self.water_level = 0.3;
        }
        if !self.pond_warp_strength.is_finite() {
            self.pond_warp_strength = 1.2;
        }
        if !self.pond_warp_scale.is_finite() {
            self.pond_warp_scale = 0.2;
        }
        if !self.pond_depth.is_finite() {
            self.pond_depth = 0.35;
        }
        if !self.pond_cell_size.is_finite() {
            self.pond_cell_size = 14.0;
        }
        if !self.pond_radius.is_finite() {
            self.pond_radius = 0.25;
        }
        if !self.pond_center_jitter.is_finite() {
            self.pond_center_jitter = 0.5;
        }
        if !self.pond_density.is_finite() {
            self.pond_density = 0.35;
        }

        self.water_level = self.water_level.clamp(-100.0, 100.0);
        self.pond_warp_strength = self.pond_warp_strength.clamp(0.0, 100.0);
        self.pond_warp_scale = self.pond_warp_scale.clamp(0.0001, 100.0);
        self.pond_depth = self.pond_depth.clamp(0.0, 100.0);
        self.pond_cell_size = self.pond_cell_size.clamp(1.0, 10_000.0);
        self.pond_radius = self.pond_radius.clamp(0.0, 1.0);
        self.pond_center_jitter = self.pond_center_jitter.clamp(0.0, 2.0);
        self.pond_density = self.pond_density.clamp(0.0, 1.0);
        self
    }

    pub fn hash<H: Hasher>(self, state: &mut H) {
        let value = self.sanitized();
        value.enabled.hash(state);
        for field in [
            value.water_level,
            value.pond_enabled as u8 as f64,
            value.pond_warp_strength,
            value.pond_warp_scale,
            value.pond_depth,
            value.pond_cell_size,
            value.pond_radius,
            value.pond_center_jitter,
            value.pond_density,
        ] {
            field.to_bits().hash(state);
        }
    }
}

#[derive(Clone, Debug)]
pub enum BiomeProfile {
    FlatMeadow(FlatMeadowSettings),
    RollingHills(RollingHillSettings),
}

#[derive(Clone, Debug)]
pub struct BiomeSettings {
    pub enabled: bool,
    pub threshold_min: f64,
    pub threshold_max: f64,
    pub blend_width: f64,
    pub height_influence: f64,
    pub surface_variation_influence: f64,
    /// Trees per candidate placement (0.0 = none, 1.0 = dense).
    pub tree_density: f64,
    /// Fraction of placed trees that are oak; the remainder is split between
    /// pine and the third tree type.
    pub tree_oak_ratio: f64,
    pub appearance: BiomeAppearance,
    pub grass_palette: Option<GrassPalette>,
    pub color_influence: f64,
    pub color_band_scale: f64,
    pub color_contrast: f64,
    pub profile: BiomeProfile,
}

impl Default for BiomeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_min: 0.0,
            threshold_max: 1.0,
            blend_width: 0.1,
            height_influence: 1.0,
            surface_variation_influence: 1.0,
            tree_density: 0.0,
            tree_oak_ratio: 0.6,
            appearance: BiomeAppearance::default(),
            grass_palette: None,
            color_influence: 0.0,
            color_band_scale: 0.05,
            color_contrast: 1.5,
            profile: BiomeProfile::FlatMeadow(FlatMeadowSettings::default()),
        }
    }
}

impl BiomeSettings {
    pub fn sanitized(mut self) -> Self {
        self.threshold_min = self.threshold_min.clamp(0.0, 1.0);
        self.threshold_max = self.threshold_max.clamp(self.threshold_min, 1.0);
        self.blend_width = self.blend_width.clamp(0.0, 0.5);
        self.height_influence = self.height_influence.clamp(0.0, 4.0);
        self.surface_variation_influence = self.surface_variation_influence.clamp(0.0, 4.0);
        self.tree_density = self.tree_density.clamp(0.0, 1.0);
        self.tree_oak_ratio = self.tree_oak_ratio.clamp(0.0, 1.0);
        self.color_band_scale = self.color_band_scale.clamp(0.001, 1.0);
        self.color_contrast = self.color_contrast.clamp(0.1, 4.0);
        self.profile = match self.profile {
            BiomeProfile::FlatMeadow(settings) => BiomeProfile::FlatMeadow(settings.sanitized()),
            BiomeProfile::RollingHills(settings) => {
                BiomeProfile::RollingHills(settings.sanitized())
            }
        };
        self
    }

    pub fn hash<H: Hasher>(&self, state: &mut H) {
        self.enabled.hash(state);
        for value in [
            self.threshold_min,
            self.threshold_max,
            self.blend_width,
            self.height_influence,
            self.surface_variation_influence,
            self.tree_density,
            self.tree_oak_ratio,
            self.color_influence,
            self.color_band_scale,
            self.color_contrast,
        ] {
            value.to_bits().hash(state);
        }
        self.appearance.hash(state);
        if let Some(palette) = self.grass_palette {
            palette.hash(state);
        } else {
            0_u8.hash(state);
        }
        match self.profile {
            BiomeProfile::FlatMeadow(settings) => {
                0_u8.hash(state);
                settings.hash(state);
            }
            BiomeProfile::RollingHills(settings) => {
                1_u8.hash(state);
                settings.hash(state);
            }
        }
    }
}

impl std::hash::Hash for ForestSettings {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.trees_enabled.hash(state);
        self.coverage.to_bits().hash(state);
        self.patch_size.to_bits().hash(state);
        self.density.to_bits().hash(state);
        self.edge_softness.to_bits().hash(state);
        self.clearing_frequency.to_bits().hash(state);
        self.min_spacing.to_bits().hash(state);
        self.size_variation.to_bits().hash(state);
        self.forest_seed.hash(state);
        self.near_render_distance.to_bits().hash(state);
        self.medium_render_distance.to_bits().hash(state);
        self.max_render_distance.to_bits().hash(state);
        self.wind_enabled.hash(state);
        self.wind_strength.to_bits().hash(state);
        self.wind_speed.to_bits().hash(state);
        self.wind_direction_x.to_bits().hash(state);
        self.wind_direction_z.to_bits().hash(state);
        self.shadow_sun_direction_x.to_bits().hash(state);
        self.shadow_sun_direction_y.to_bits().hash(state);
        self.shadow_sun_direction_z.to_bits().hash(state);
        self.shadow_radius.to_bits().hash(state);
        self.shadow_darkness.to_bits().hash(state);
        self.shadow_distance.to_bits().hash(state);
        self.vegetation_batch_size.to_bits().hash(state);
        self.vegetation_batching_enabled.hash(state);
        self.vegetation_lod_enabled.hash(state);
        self.vegetation_lod0_distance.to_bits().hash(state);
        self.vegetation_lod1_distance.to_bits().hash(state);
        self.vegetation_lod2_distance.to_bits().hash(state);
        self.vegetation_wind_max_distance.to_bits().hash(state);
    }
}

#[derive(Clone, Debug)]
pub struct TerrainSettings {
    pub base: BaseTerrainSettings,
    pub biomes: Vec<BiomeSettings>,
    pub water: WaterSettings,
    pub forest: ForestSettings,
}

impl Default for TerrainSettings {
    fn default() -> Self {
        Self {
            base: BaseTerrainSettings::default(),
            biomes: vec![BiomeSettings::default()],
            water: WaterSettings::default(),
            forest: ForestSettings::default(),
        }
    }
}

impl TerrainSettings {
    pub fn sanitized(mut self) -> Self {
        self.base = self.base.sanitized();
        self.water = self.water.sanitized();
        self.biomes = self
            .biomes
            .into_iter()
            .map(BiomeSettings::sanitized)
            .collect();
        self.forest = self.forest.sanitized();
        self
    }

    pub fn signature(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let settings = self.clone().sanitized();
        settings.base.hash(&mut hasher);
        settings.water.hash(&mut hasher);
        settings.forest.hash(&mut hasher);
        settings.biomes.len().hash(&mut hasher);
        for biome in &settings.biomes {
            biome.hash(&mut hasher);
        }
        hasher.finish()
    }
}

#[derive(Clone, Debug)]
pub struct TreeVariant {
    pub spawn_weight: f64,
    pub min_scale: f64,
    pub max_scale: f64,
    pub use_silhouette_mesh: bool,
    pub tree_type_index: u8,
}

impl Default for TreeVariant {
    fn default() -> Self {
        Self {
            spawn_weight: 1.0,
            min_scale: 0.8,
            max_scale: 1.2,
            use_silhouette_mesh: false,
            tree_type_index: 0,
        }
    }
}

impl std::hash::Hash for TreeVariant {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.spawn_weight.to_bits().hash(state);
        self.min_scale.to_bits().hash(state);
        self.max_scale.to_bits().hash(state);
        self.use_silhouette_mesh.hash(state);
        self.tree_type_index.hash(state);
    }
}

#[derive(Clone, Debug)]
pub struct ForestSettings {
    pub trees_enabled: bool,
    pub coverage: f64,
    pub patch_size: f64,
    pub density: f64,
    pub edge_softness: f64,
    pub clearing_frequency: f64,
    pub min_spacing: f64,
    pub size_variation: f64,
    pub forest_seed: u32,
    pub near_render_distance: f64,
    pub medium_render_distance: f64,
    pub max_render_distance: f64,
    pub wind_enabled: bool,
    pub wind_strength: f64,
    pub wind_speed: f64,
    pub wind_direction_x: f64,
    pub wind_direction_z: f64,
    pub shadow_sun_direction_x: f64,
    pub shadow_sun_direction_y: f64,
    pub shadow_sun_direction_z: f64,
    pub shadow_radius: f64,
    pub shadow_darkness: f64,
    pub shadow_distance: f64,
    pub vegetation_batch_size: f64,
    pub vegetation_batching_enabled: bool,
    pub vegetation_lod_enabled: bool,
    pub vegetation_lod0_distance: f64,
    pub vegetation_lod1_distance: f64,
    pub vegetation_lod2_distance: f64,
    pub vegetation_wind_max_distance: f64,
    pub variants: Vec<TreeVariant>,
}

impl Default for ForestSettings {
    fn default() -> Self {
        Self {
            trees_enabled: true,
            coverage: 0.35,
            patch_size: 120.0,
            density: 0.6,
            edge_softness: 0.25,
            clearing_frequency: 0.15,
            min_spacing: 4.0,
            size_variation: 0.3,
            forest_seed: 42,
            near_render_distance: 200.0,
            medium_render_distance: 400.0,
            max_render_distance: 800.0,
            wind_enabled: true,
            wind_strength: 0.3,
            wind_speed: 2.0,
            wind_direction_x: 1.0,
            wind_direction_z: 0.0,
            shadow_sun_direction_x: -0.45,
            shadow_sun_direction_y: 0.62,
            shadow_sun_direction_z: -0.55,
            shadow_radius: 3.0,
            shadow_darkness: 0.6,
            shadow_distance: 200.0,
            vegetation_batch_size: 16.0,
            vegetation_batching_enabled: true,
            vegetation_lod_enabled: true,
            vegetation_lod0_distance: 80.0,
            vegetation_lod1_distance: 200.0,
            vegetation_lod2_distance: 400.0,
            vegetation_wind_max_distance: 150.0,
            variants: vec![
                TreeVariant {
                    spawn_weight: 0.6,
                    min_scale: 0.8,
                    max_scale: 1.2,
                    use_silhouette_mesh: true,
                    tree_type_index: 0,
                },
                TreeVariant {
                    spawn_weight: 0.24,
                    min_scale: 0.8,
                    max_scale: 1.2,
                    use_silhouette_mesh: false,
                    tree_type_index: 1,
                },
                TreeVariant {
                    spawn_weight: 0.16,
                    min_scale: 0.8,
                    max_scale: 1.2,
                    use_silhouette_mesh: false,
                    tree_type_index: 2,
                },
            ],
        }
    }
}

impl ForestSettings {
    pub fn sanitized(mut self) -> Self {
        self.coverage = self.coverage.clamp(0.0, 1.0);
        self.patch_size = self.patch_size.clamp(10.0, 1000.0);
        self.density = self.density.clamp(0.0, 1.0);
        self.edge_softness = self.edge_softness.clamp(0.0, 1.0);
        self.clearing_frequency = self.clearing_frequency.clamp(0.0, 1.0);
        self.min_spacing = self.min_spacing.clamp(1.0, 64.0);
        self.size_variation = self.size_variation.clamp(0.0, 1.0);
        self.wind_strength = self.wind_strength.clamp(0.0, 5.0);
        self.wind_speed = self.wind_speed.clamp(0.0, 20.0);
        self.wind_direction_x = self.wind_direction_x.clamp(-1.0, 1.0);
        self.wind_direction_z = self.wind_direction_z.clamp(-1.0, 1.0);

        let sun_len = (self.shadow_sun_direction_x * self.shadow_sun_direction_x
            + self.shadow_sun_direction_y * self.shadow_sun_direction_y
            + self.shadow_sun_direction_z * self.shadow_sun_direction_z)
            .sqrt();
        if sun_len > 0.001 {
            self.shadow_sun_direction_x /= sun_len;
            self.shadow_sun_direction_y /= sun_len;
            self.shadow_sun_direction_z /= sun_len;
        }
        self.shadow_radius = self.shadow_radius.clamp(0.5, 32.0);
        self.shadow_darkness = self.shadow_darkness.clamp(0.0, 1.0);
        self.shadow_distance = self.shadow_distance.clamp(10.0, 10000.0);
        self.vegetation_batch_size = self.vegetation_batch_size.clamp(4.0, 64.0);
        self.vegetation_lod0_distance = self.vegetation_lod0_distance.clamp(10.0, 10000.0);
        self.vegetation_lod1_distance = self.vegetation_lod1_distance.clamp(10.0, 10000.0);
        self.vegetation_lod2_distance = self.vegetation_lod2_distance.clamp(10.0, 10000.0);
        self.vegetation_wind_max_distance = self.vegetation_wind_max_distance.clamp(0.0, 10000.0);
        self
    }
}
