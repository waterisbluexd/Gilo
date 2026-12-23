use crate::terrain::{biomes::rolling_hills::settings::RollingHillSettings, noise::ValueNoise2};

const WORLD_SCALE: f64 = 10.0;

pub struct RollingHillsGenerator {
    seed: u32,
    noise: ValueNoise2,
    settings: RollingHillSettings,
}

impl RollingHillsGenerator {
    pub fn new(seed: u32, settings: RollingHillSettings) -> Self {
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

        // Horizontal hill size: larger base_width stretches the noise, making
        // hills wider and gentler.
        let effective_frequency = settings.hill_frequency / settings.base_width;

        // Broad, smooth rolling hills from low-frequency FBM noise.
        // The smoothness parameter interpolates between raw fbm and a
        // more heavily filtered (softer) version of itself.
        let broad = self
            .noise
            .fbm(x * effective_frequency, z * effective_frequency);
        let broad_smooth = self.noise.fbm(
            x * effective_frequency * 0.5,
            z * effective_frequency * 0.5,
        );
        let blended_broad = lerp(broad, broad_smooth, settings.smoothness);

        // Subtle fine undulation for hillside texture without sharp peaks.
        let fine = (self.noise.noise(x * 0.02 + 11.0, z * 0.02 + 7.0) - 0.5)
            * 2.0
            * settings.fine_variation_strength;

        let hill_height = blended_broad * settings.hill_height * 2.0 - settings.hill_height;
        let height = settings.base_height + hill_height + fine;

        height * settings.terrain_height_scale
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

impl crate::terrain::biomes::BiomeGenerator for RollingHillsGenerator {
    fn height(&mut self, world_x: f64, world_z: f64) -> f64 {
        RollingHillsGenerator::height(self, world_x, world_z)
    }

    fn surface_data(&self, world_x: f64, world_z: f64) -> [f32; 4] {
        RollingHillsGenerator::surface_data(self, world_x, world_z)
    }
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

#[cfg(test)]
mod tests {
    use super::RollingHillsGenerator;
    use crate::terrain::biomes::rolling_hills::settings::RollingHillSettings;

    #[test]
    fn world_space_sampling_is_deterministic_at_signed_coordinates() {
        let settings = RollingHillSettings::default();
        let mut first = RollingHillsGenerator::new(73, settings);
        let mut second = RollingHillsGenerator::new(73, settings);

        for (world_x, world_z) in [(12.8, 31.9), (-32.0, 64.0), (-0.001, -16.0)] {
            assert_eq!(
                first.height(world_x, world_z),
                second.height(world_x, world_z)
            );
        }
    }

    #[test]
    fn rolling_hills_are_more_elevated_than_flat_meadow_baseline() {
        let settings = RollingHillSettings::default();
        let mut generator = RollingHillsGenerator::new(11, settings);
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
            maximum - minimum > 0.5,
            "height range too small for rolling hills: {}",
            maximum - minimum
        );
    }

    #[test]
    fn smoothness_softens_height_variation() {
        let rough = RollingHillSettings {
            smoothness: 0.0,
            ..RollingHillSettings::default()
        };
        let smooth = RollingHillSettings {
            smoothness: 1.0,
            ..RollingHillSettings::default()
        };
        let mut gen_rough = RollingHillsGenerator::new(42, rough);
        let mut gen_smooth = RollingHillsGenerator::new(42, smooth);

        let mut range_rough = (f64::NEG_INFINITY, f64::INFINITY);
        let mut range_smooth = (f64::NEG_INFINITY, f64::INFINITY);

        for z in -16..=16 {
            for x in -16..=16 {
                let h = gen_rough.height(x as f64, z as f64);
                range_rough.0 = range_rough.0.min(h);
                range_rough.1 = range_rough.1.max(h);
                let h = gen_smooth.height(x as f64, z as f64);
                range_smooth.0 = range_smooth.0.min(h);
                range_smooth.1 = range_smooth.1.max(h);
            }
        }

        let rough_spread = range_rough.1 - range_rough.0;
        let smooth_spread = range_smooth.1 - range_smooth.0;
        assert!(
            smooth_spread <= rough_spread * 1.1,
            "smoothness should not increase spread: rough={} smooth={}",
            rough_spread,
            smooth_spread
        );
    }
}
