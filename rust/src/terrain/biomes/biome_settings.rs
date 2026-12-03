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
}

impl Default for TerrainSettings {
    fn default() -> Self {
        Self {
            base: BaseTerrainSettings::default(),
            biomes: vec![BiomeSettings::default()],
        }
    }
}

impl TerrainSettings {
    pub fn sanitized(mut self) -> Self {
        self.base = self.base.sanitized();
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
        settings.biomes.len().hash(&mut hasher);
        for biome in &settings.biomes {
            biome.hash(&mut hasher);
        }
        hasher.finish()
    }
}
