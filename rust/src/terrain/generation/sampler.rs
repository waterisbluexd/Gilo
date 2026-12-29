use super::TerrainSettings;
use crate::terrain::{
    biomes::{self, biome_blending::normalized_weights_into, biome_settings::BiomeFields},
    noise::ValueNoise2,
    water::apply_water_height,
};

pub(crate) struct WorldSampler {
    pub(crate) noise: ValueNoise2,
    pub(super) biome_generators: Vec<Box<dyn biomes::BiomeGenerator>>,
    pub(crate) weights: Vec<f64>,
    last_weight_fields: Option<BiomeFields>,
    last_fields_x: f64,
    last_fields_z: f64,
    last_fields: Option<BiomeFields>,
    has_last_fields: bool,
}

impl WorldSampler {
    pub(crate) fn new(seed: u32, settings: &TerrainSettings) -> Self {
        Self {
            noise: ValueNoise2::new(if seed == 0 { 1 } else { seed }),
            biome_generators: settings
                .biomes
                .iter()
                .map(|biome| biomes::create_generator(seed, biome))
                .collect(),
            weights: Vec::with_capacity(settings.biomes.len()),
            last_weight_fields: None,
            last_fields_x: f64::NAN,
            last_fields_z: f64::NAN,
            last_fields: None,
            has_last_fields: false,
        }
    }

    pub(crate) fn prepare_weights(&mut self, settings: &TerrainSettings, fields: BiomeFields) {
        if self.last_weight_fields != Some(fields) {
            normalized_weights_into(&settings.biomes, fields, &mut self.weights);
            self.last_weight_fields = Some(fields);
        }
    }

    pub(crate) fn fields(&mut self, x: f64, z: f64, settings: &TerrainSettings) -> BiomeFields {
        if self.has_last_fields && self.last_fields_x == x && self.last_fields_z == z {
            return self.last_fields.unwrap();
        }
        let base = settings.base;
        let elevation = self.noise.fbm(x * base.noise_scale, z * base.noise_scale);
        let fields = BiomeFields {
            elevation,
            erosion: 0.0,
            temperature: 0.0,
            humidity: 0.0,
        };
        self.last_fields_x = x;
        self.last_fields_z = z;
        self.last_fields = Some(fields);
        self.has_last_fields = true;
        fields
    }

    pub(crate) fn height(&mut self, x: f64, z: f64, settings: &TerrainSettings) -> f64 {
        let terrain_height = self.height_without_water(x, z, settings);
        apply_water_height(terrain_height, x, z, &self.noise, &settings.water)
    }

    pub(crate) fn height_without_water(
        &mut self,
        x: f64,
        z: f64,
        settings: &TerrainSettings,
    ) -> f64 {
        let fields = self.fields(x, z, settings);
        self.prepare_weights(settings, fields);
        let base_height =
            settings.base.elevation + (fields.elevation - 0.5) * settings.base.elevation_variation;
        let mut biome_contribution = 0.0;
        for (index, (biome, weight)) in settings
            .biomes
            .iter()
            .zip(self.weights.iter().copied())
            .enumerate()
        {
            if weight <= 0.0 {
                continue;
            }
            if biome.enabled {
                biome_contribution +=
                    self.biome_generators[index].height(x, z) * weight * biome.height_influence;
            }
        }
        base_height + biome_contribution
    }
}
