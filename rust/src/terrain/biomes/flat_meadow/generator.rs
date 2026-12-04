use crate::terrain::{biomes::flat_meadow::settings::FlatMeadowSettings, noise::ValueNoise2};

const WORLD_SCALE: f64 = 10.0;

pub struct FlatMeadowGenerator {
    seed: u32,
    noise: ValueNoise2,
    settings: FlatMeadowSettings,
}

impl FlatMeadowGenerator {
    pub fn new(seed: u32, settings: FlatMeadowSettings) -> Self {
        let seed = if seed == 0 { 1 } else { seed };
        let settings = settings.sanitized();
        Self {
            seed,
            noise: ValueNoise2::new(seed),
            settings,
        }
    }

    pub fn height(&mut self, world_x: f64, world_z: f64) -> f64 {
        let settings = self.settings;
        let x = world_x * WORLD_SCALE;
        let z = world_z * WORLD_SCALE;
        let terrain_height = (self.noise.fbm(x * 0.006 + 3.0, z * 0.006 + 8.0) - 0.5)
            * 2.0
            * settings.broad_variation_strength
            + self.detail_variation(x, z)
            + (settings.base_height - 5.0);
        let step_height = 1.5;
        let step_position = terrain_height / step_height;
        let lower_step = step_position.floor();
        let transition_start = (1.0 - settings.plateau_softness) * 0.5;
        let transition_end = (1.0 + settings.plateau_softness) * 0.5;
        let stepped_height = (lower_step
            + smoothstep(transition_start, transition_end, step_position - lower_step))
            * step_height;
        lerp(terrain_height, stepped_height, settings.plateau_influence)
            * settings.terrain_height_scale
    }

    fn detail_variation(&self, x: f64, z: f64) -> f64 {
        let settings = self.settings;
        (self.noise.noise(x * 0.035 + 11.0, z * 0.035) - 0.5)
            * 2.0
            * settings.medium_variation_strength
            + (self.noise.noise(x * 0.09, z * 0.09 + 3.0) - 0.5)
                * 2.0
                * settings.fine_variation_strength
    }

    pub fn surface_data(&self, world_x: f64, world_z: f64) -> [f32; 4] {
        let settings = self.settings;
        let x = world_x * WORLD_SCALE * settings.noise_scale;
        let z = world_z * WORLD_SCALE * settings.noise_scale;
        let color_field = 0.6 * self.noise.fbm(x * 0.022 + 30.0, z * 0.022)
            + 0.4 * self.noise.noise(x * 0.07 + 7.0, z * 0.07 + 2.0);
        let meadow = ((color_field - 0.5) * 1.9 + 0.5).clamp(0.0, 1.0);
        let cell_x = x.floor() as i64;
        let cell_z = z.floor() as i64;
        [
            meadow as f32,
            self.integer_hash(cell_x, cell_z + 500) as f32,
            self.noise.noise(x * 0.22 + 4.0, z * 0.22) as f32,
            self.integer_hash(cell_x + 99, cell_z) as f32,
        ]
    }

    fn integer_hash(&self, x: i64, z: i64) -> f64 {
        let seed = self.seed as i32;
        let mut value = (x as i32)
            .wrapping_mul(374_761_393)
            .wrapping_add((z as i32).wrapping_mul(668_265_263))
            .wrapping_add(seed.wrapping_mul(131)) as u32;
        value = (value ^ (value >> 13)).wrapping_mul(1_274_126_177);
        ((value ^ (value >> 16)) as f64) / 4_294_967_296.0
    }
}

impl crate::terrain::biomes::BiomeGenerator for FlatMeadowGenerator {
    fn height(&mut self, world_x: f64, world_z: f64) -> f64 {
        FlatMeadowGenerator::height(self, world_x, world_z)
    }

    fn surface_data(&self, world_x: f64, world_z: f64) -> [f32; 4] {
        FlatMeadowGenerator::surface_data(self, world_x, world_z)
    }
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    if edge0 >= edge1 {
        return if value >= edge1 { 1.0 } else { 0.0 };
    }
    let value = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use super::FlatMeadowGenerator;
    use crate::terrain::biomes::flat_meadow::settings::FlatMeadowSettings;

    #[test]
    fn world_space_sampling_is_deterministic_at_signed_coordinates() {
        let settings = FlatMeadowSettings::default();
        let mut first = FlatMeadowGenerator::new(73, settings);
        let mut second = FlatMeadowGenerator::new(73, settings);

        for (world_x, world_z) in [(12.8, 31.9), (-32.0, 64.0), (-0.001, -16.0)] {
            assert_eq!(
                first.height(world_x, world_z),
                second.height(world_x, world_z)
            );
        }
    }

    #[test]
    fn medium_and_fine_noise_remain_subtle() {
        let generator = FlatMeadowGenerator::new(19, FlatMeadowSettings::default());
        let detail_limit = generator.settings.medium_variation_strength
            + generator.settings.fine_variation_strength;
        assert!(detail_limit < generator.settings.broad_variation_strength);

        for z in -20..=20 {
            for x in -20..=20 {
                assert!(generator.detail_variation(x as f64, z as f64).abs() <= detail_limit);
            }
        }
    }

    #[test]
    fn default_settings_generate_non_flat_terrain() {
        let mut generator = FlatMeadowGenerator::new(11, FlatMeadowSettings::default());
        let mut minimum = f64::INFINITY;
        let mut maximum = f64::NEG_INFINITY;

        for z in -16..=16 {
            for x in -16..=16 {
                let height = generator.height(x as f64, z as f64);
                minimum = minimum.min(height);
                maximum = maximum.max(height);
            }
        }

        assert!(
            maximum - minimum > 0.3,
            "height range: {}",
            maximum - minimum
        );
    }
}
