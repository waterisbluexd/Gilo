use std::collections::HashMap;

use crate::terrain::{biomes::flat_meadow::settings::FlatMeadowSettings, noise::ValueNoise2};

const WORLD_SCALE: f64 = 10.0;

#[derive(Clone, Copy)]
struct Mound {
    center_x: f64,
    center_z: f64,
    radius: f64,
    amplitude: f64,
    aspect: f64,
    cosine: f64,
    sine: f64,
    enabled: bool,
}

pub struct FlatMeadowGenerator {
    seed: u32,
    noise: ValueNoise2,
    hill_size: f64,
    mound_cache: HashMap<(i64, i64), Mound>,
    settings: FlatMeadowSettings,
}

impl FlatMeadowGenerator {
    pub fn new(seed: u32, settings: FlatMeadowSettings) -> Self {
        let seed = if seed == 0 { 1 } else { seed };
        let settings = settings.sanitized();
        Self {
            seed,
            noise: ValueNoise2::new(seed),
            hill_size: settings.landform_spacing * WORLD_SCALE,
            mound_cache: HashMap::new(),
            settings,
        }
    }

    pub fn height(&mut self, world_x: f64, world_z: f64) -> f64 {
        let settings = self.settings;
        let x = world_x * WORLD_SCALE;
        let z = world_z * WORLD_SCALE;
        let warp_distance = self.hill_size * settings.domain_warp_strength;
        let warped_x = x + (self.noise.noise(x * 0.011 + 5.0, z * 0.011) - 0.5) * warp_distance;
        let warped_z = z + (self.noise.noise(x * 0.011, z * 0.011 + 9.0) - 0.5) * warp_distance;
        let cell_x = (warped_x / self.hill_size).floor() as i64;
        let cell_z = (warped_z / self.hill_size).floor() as i64;
        let mut mound_sum = 0.0;
        for offset_z in -1..=1 {
            for offset_x in -1..=1 {
                let mound = self.mound(cell_x + offset_x, cell_z + offset_z);
                if !mound.enabled {
                    continue;
                }
                let dx = warped_x - mound.center_x;
                let dz = warped_z - mound.center_z;
                let ellipse_x =
                    (dx * mound.cosine + dz * mound.sine) / (mound.radius * mound.aspect);
                let ellipse_z =
                    (-dx * mound.sine + dz * mound.cosine) / (mound.radius / mound.aspect);
                let distance = ellipse_x.hypot(ellipse_z);
                if distance < 1.0 {
                    mound_sum += mound.amplitude
                        * landform_weight(distance, settings.landform_core_fraction);
                }
            }
        }

        let landform_limit = settings.landform_height_variation;
        let landform_field = if landform_limit > 0.0 {
            landform_limit * (mound_sum / landform_limit).tanh()
        } else {
            0.0
        };
        let terrain_height = landform_field
            + (self.noise.fbm(x * 0.006 + 3.0, z * 0.006 + 8.0) - 0.5)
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

    fn mound(&mut self, cell_x: i64, cell_z: i64) -> Mound {
        if let Some(mound) = self.mound_cache.get(&(cell_x, cell_z)) {
            return *mound;
        }
        let jitter =
            |sampler: &Self, index: i64| sampler.integer_hash(cell_x, cell_z + index * 1000);
        let angle = jitter(self, 7) * std::f64::consts::PI;
        let mound = Mound {
            center_x: (cell_x as f64 + 0.15 + 0.7 * jitter(self, 1)) * self.hill_size,
            center_z: (cell_z as f64 + 0.15 + 0.7 * jitter(self, 2)) * self.hill_size,
            radius: self.hill_size
                * lerp(
                    self.settings.landform_radius_min,
                    self.settings.landform_radius_max,
                    jitter(self, 3),
                ),
            amplitude: (jitter(self, 4) * 2.0 - 1.0) * self.settings.landform_height_variation,
            aspect: lerp(
                self.settings.landform_aspect_min,
                self.settings.landform_aspect_max,
                jitter(self, 6),
            ),
            cosine: angle.cos(),
            sine: angle.sin(),
            enabled: jitter(self, 8) < 0.88,
        };
        self.mound_cache.insert((cell_x, cell_z), mound);
        mound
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

fn landform_weight(distance: f64, core_fraction: f64) -> f64 {
    1.0 - smoothstep(core_fraction, 1.0, distance)
}

#[cfg(test)]
mod tests {
    use super::{FlatMeadowGenerator, landform_weight};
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
    fn landform_falloff_is_smooth_at_core_and_outer_edge() {
        let core = 0.28;
        let epsilon = 1e-5;
        assert_eq!(landform_weight(core, core), 1.0);
        assert_eq!(landform_weight(1.0, core), 0.0);
        assert!(
            (landform_weight(core - epsilon, core) - landform_weight(core + epsilon, core)).abs()
                < 1e-8
        );
        assert!(landform_weight(1.0 - epsilon, core) < 1e-8);
    }

    #[test]
    fn medium_and_fine_noise_remain_subtle() {
        let generator = FlatMeadowGenerator::new(19, FlatMeadowSettings::default());
        let detail_limit = generator.settings.medium_variation_strength
            + generator.settings.fine_variation_strength;
        assert!(detail_limit < generator.settings.landform_height_variation);

        for z in -20..=20 {
            for x in -20..=20 {
                assert!(generator.detail_variation(x as f64, z as f64).abs() <= detail_limit);
            }
        }
    }

    #[test]
    fn default_settings_generate_non_flat_landforms() {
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
            maximum - minimum > 1.0,
            "height range: {}",
            maximum - minimum
        );
    }
}
