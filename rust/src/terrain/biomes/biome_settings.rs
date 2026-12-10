use std::hash::{Hash, Hasher};

use super::flat_meadow::settings::FlatMeadowSettings;

#[derive(Clone, Copy, Debug)]
pub struct BiomeAppearance {
    pub base: [f32; 4],
    pub secondary: [f32; 4],
    pub highlight: [f32; 4],
    pub shadow: [f32; 4],
}

impl Default for BiomeAppearance {
    fn default() -> Self {
        Self {
            base: [0.3451, 0.6314, 0.1804, 1.0],
            secondary: [0.8314, 0.7216, 0.2431, 1.0],
            highlight: [0.9412, 0.8627, 0.4471, 1.0],
            shadow: [0.0941, 0.2392, 0.1098, 1.0],
        }
    }
}

impl BiomeAppearance {
    pub fn hash<H: Hasher>(self, state: &mut H) {
        for color in [self.base, self.secondary, self.highlight, self.shadow] {
            for channel in color {
                channel.to_bits().hash(state);
            }
        }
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
    pub low_ground_start_offset: f64,
    pub low_ground_end_offset: f64,
    pub ocean_threshold_low: f64,
    pub ocean_threshold_high: f64,
    pub ocean_depth: f64,
    pub pond_threshold_low: f64,
    pub pond_threshold_high: f64,
    pub pond_scale: f64,
    pub pond_warp_strength: f64,
    pub pond_warp_scale: f64,
    pub pond_depth: f64,
    pub pond_cell_size: f64,
    pub pond_radius: f64,
    pub pond_center_jitter: f64,
    pub pond_density: f64,
    pub river_threshold_inner: f64,
    pub river_threshold_outer: f64,
    pub river_depth: f64,
    pub river_spacing: f64,
    pub river_offset: f64,
}

impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            water_level: 0.3,
            low_ground_start_offset: 0.3,
            low_ground_end_offset: 0.8,
            ocean_threshold_low: 0.36,
            ocean_threshold_high: 0.46,
            ocean_depth: 2.0,
            pond_threshold_low: 0.55,
            pond_threshold_high: 0.995,
            pond_scale: 0.22,
            pond_warp_strength: 1.5,
            pond_warp_scale: 0.15,
            pond_depth: 0.25,
            pond_cell_size: 30.0,
            pond_radius: 0.35,
            pond_center_jitter: 0.6,
            pond_density: 0.3,
            river_threshold_inner: 0.5,
            river_threshold_outer: 4.0,
            river_depth: 0.3,
            river_spacing: 220.0,
            river_offset: 20.0,
        }
    }
}

impl WaterSettings {
    pub fn sanitized(mut self) -> Self {
        if !self.water_level.is_finite() {
            self.water_level = 0.3;
        }
        if !self.ocean_threshold_low.is_finite() {
            self.ocean_threshold_low = 0.36;
        }
        if !self.ocean_threshold_high.is_finite() {
            self.ocean_threshold_high = 0.46;
        }
        if !self.low_ground_start_offset.is_finite() {
            self.low_ground_start_offset = 0.3;
        }
        if !self.low_ground_end_offset.is_finite() {
            self.low_ground_end_offset = 0.8;
        }
        if !self.pond_threshold_low.is_finite() {
            self.pond_threshold_low = 0.55;
        }
        if !self.pond_threshold_high.is_finite() {
            self.pond_threshold_high = 0.995;
        }
        if !self.pond_scale.is_finite() {
            self.pond_scale = 0.22;
        }
        if !self.pond_warp_strength.is_finite() {
            self.pond_warp_strength = 1.5;
        }
        if !self.pond_warp_scale.is_finite() {
            self.pond_warp_scale = 0.15;
        }
        if !self.river_threshold_inner.is_finite() {
            self.river_threshold_inner = 0.5;
        }
        if !self.river_threshold_outer.is_finite() {
            self.river_threshold_outer = 4.0;
        }
        if !self.ocean_depth.is_finite() {
            self.ocean_depth = 2.0;
        }
        if !self.pond_depth.is_finite() {
            self.pond_depth = 0.25;
        }
        if !self.pond_cell_size.is_finite() {
            self.pond_cell_size = 30.0;
        }
        if !self.pond_radius.is_finite() {
            self.pond_radius = 0.35;
        }
        if !self.pond_center_jitter.is_finite() {
            self.pond_center_jitter = 0.6;
        }
        if !self.pond_density.is_finite() {
            self.pond_density = 0.3;
        }
        if !self.river_depth.is_finite() {
            self.river_depth = 0.3;
        }
        if !self.river_spacing.is_finite() {
            self.river_spacing = 220.0;
        }
        if !self.river_offset.is_finite() {
            self.river_offset = 20.0;
        }

        self.water_level = self.water_level.clamp(-100.0, 100.0);
        self.low_ground_start_offset = self.low_ground_start_offset.clamp(0.0, 100.0);
        self.low_ground_end_offset = self
            .low_ground_end_offset
            .clamp(self.low_ground_start_offset + f64::EPSILON, 200.0);
        self.ocean_threshold_low = self.ocean_threshold_low.clamp(0.0, 1.0 - f64::EPSILON);
        self.ocean_threshold_high = self
            .ocean_threshold_high
            .clamp(self.ocean_threshold_low + f64::EPSILON, 1.0);
        self.pond_threshold_low = self.pond_threshold_low.clamp(0.0, 1.0 - f64::EPSILON);
        self.pond_threshold_high = self
            .pond_threshold_high
            .clamp(self.pond_threshold_low + f64::EPSILON, 1.0);
        self.pond_scale = self.pond_scale.clamp(0.0001, 100.0);
        self.pond_warp_strength = self.pond_warp_strength.clamp(0.0, 100.0);
        self.pond_warp_scale = self.pond_warp_scale.clamp(0.0001, 100.0);
        self.river_threshold_inner = self.river_threshold_inner.clamp(0.0, 99_999.0);
        self.river_threshold_outer = self
            .river_threshold_outer
            .max(self.river_threshold_inner + f64::EPSILON);
        self.ocean_depth = self.ocean_depth.clamp(0.0, 100.0);
        self.pond_depth = self.pond_depth.clamp(0.0, 100.0);
        self.pond_cell_size = self.pond_cell_size.clamp(1.0, 10_000.0);
        self.pond_radius = self.pond_radius.clamp(0.0, 1.0);
        self.pond_center_jitter = self.pond_center_jitter.clamp(0.0, 2.0);
        self.pond_density = self.pond_density.clamp(0.0, 1.0);
        self.river_depth = self.river_depth.clamp(0.0, 100.0);
        self.river_spacing = self.river_spacing.clamp(1.0, 100_000.0);
        self.river_offset = self.river_offset.clamp(-100_000.0, 100_000.0);
        self
    }

    pub fn hash<H: Hasher>(self, state: &mut H) {
        let value = self.sanitized();
        value.enabled.hash(state);
        for field in [
            value.water_level,
            value.low_ground_start_offset,
            value.low_ground_end_offset,
            value.ocean_threshold_low,
            value.ocean_threshold_high,
            value.ocean_depth,
            value.pond_threshold_low,
            value.pond_threshold_high,
            value.pond_scale,
            value.pond_warp_strength,
            value.pond_warp_scale,
            value.pond_depth,
            value.pond_cell_size,
            value.pond_radius,
            value.pond_center_jitter,
            value.pond_density,
            value.river_threshold_inner,
            value.river_threshold_outer,
            value.river_depth,
            value.river_spacing,
            value.river_offset,
        ] {
            field.to_bits().hash(state);
        }
    }
}

#[derive(Clone, Debug)]
pub enum BiomeProfile {
    FlatMeadow(FlatMeadowSettings),
}

#[derive(Clone, Debug)]
pub struct BiomeSettings {
    pub enabled: bool,
    pub threshold_min: f64,
    pub threshold_max: f64,
    pub blend_width: f64,
    pub height_influence: f64,
    pub surface_variation_influence: f64,
    pub appearance: BiomeAppearance,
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
            appearance: BiomeAppearance::default(),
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
        self.profile = match self.profile {
            BiomeProfile::FlatMeadow(settings) => BiomeProfile::FlatMeadow(settings.sanitized()),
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
        ] {
            value.to_bits().hash(state);
        }
        self.appearance.hash(state);
        match self.profile {
            BiomeProfile::FlatMeadow(settings) => {
                0_u8.hash(state);
                settings.hash(state);
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct TerrainSettings {
    pub base: BaseTerrainSettings,
    pub biomes: Vec<BiomeSettings>,
    pub water: WaterSettings,
}

impl Default for TerrainSettings {
    fn default() -> Self {
        Self {
            base: BaseTerrainSettings::default(),
            biomes: vec![BiomeSettings::default()],
            water: WaterSettings::default(),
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
        self
    }

    pub fn signature(&self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let settings = self.clone().sanitized();
        settings.base.hash(&mut hasher);
        settings.water.hash(&mut hasher);
        settings.biomes.len().hash(&mut hasher);
        for biome in &settings.biomes {
            biome.hash(&mut hasher);
        }
        hasher.finish()
    }
}
