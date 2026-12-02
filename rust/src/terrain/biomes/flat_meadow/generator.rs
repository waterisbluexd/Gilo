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
            hill_size: settings.hill_size * WORLD_SCALE,
            mound_cache: HashMap::new(),
            settings,
        }
    }

    pub fn height(&mut self, world_x: f64, world_z: f64) -> f64 {
        let settings = self.settings;
        let x = world_x * WORLD_SCALE * settings.noise_scale;
        let z = world_z * WORLD_SCALE * settings.noise_scale;
        let warped_x = x + (self.noise.noise(x * 0.011 + 5.0, z * 0.011) - 0.5) * 52.0;
        let warped_z = z + (self.noise.noise(x * 0.011, z * 0.011 + 9.0) - 0.5) * 52.0;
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
                        * settings.rolling_intensity
                        * (1.0 - smoothstep(settings.flatness, 1.0, distance));
                }
            }
        }

        let mound_field = 6.5 * (mound_sum / 6.5).tanh();
        let base_height = mound_field
            + (self.noise.fbm(x * 0.006 + 3.0, z * 0.006 + 8.0) - 0.5)
                * 5.0
                * settings.height_variation
            + (self.noise.noise(x * 0.045 + 11.0, z * 0.045) - 0.5)
                * 0.9
                * settings.surface_detail_intensity
            + (self.noise.noise(x * 0.11, z * 0.11 + 3.0) - 0.5)
                * 0.3
                * settings.surface_detail_intensity
            + (settings.base_height - 5.0);
        let step_height = 1.5;
        let step_position = base_height / step_height;
        let lower_step = step_position.floor();
        let stepped_height =
            (lower_step + smoothstep(0.38, 0.62, step_position - lower_step)) * step_height;
        let height = lerp(base_height, stepped_height, settings.soft_ledges).max(-4.6) + 5.0;
        (height.max(0.4) - 5.0) * settings.bump_height / WORLD_SCALE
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
            radius: self.hill_size * (0.4 + 0.4 * jitter(self, 3)),
            amplitude: if jitter(self, 4) > 0.2 {
                1.5 + jitter(self, 5) * 4.5
            } else {
                -(1.0 + jitter(self, 5) * 2.2)
            },
            aspect: 0.7 + 0.7 * jitter(self, 6),
            cosine: angle.cos(),
            sine: angle.sin(),
            enabled: jitter(self, 8) < 0.82,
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
