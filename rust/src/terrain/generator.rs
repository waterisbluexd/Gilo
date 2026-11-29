use std::{collections::HashMap, time::Instant};

pub const CHUNK_RESOLUTION: usize = 128;
pub const CHUNK_SIZE: f64 = 32.0;
pub const WORLD_SCALE: f64 = 10.0;
pub const DEFAULT_HILL_SIZE: f64 = 6.2;
pub const DEFAULT_FLAT_TOPS: f64 = 0.30;
pub const DEFAULT_SOFT_LEDGES: f64 = 0.40;
pub const DEFAULT_BUMP_HEIGHT: f64 = 1.50;
const SHADOW_STRIDE: usize = 2;
const SHADOW_MARGIN: usize = 2;

#[derive(Clone, Copy, Debug)]
pub struct TerrainSettings {
    pub hill_size: f64,
    pub flat_tops: f64,
    pub soft_ledges: f64,
    pub bump_height: f64,
}

impl Default for TerrainSettings {
    fn default() -> Self {
        Self {
            hill_size: DEFAULT_HILL_SIZE,
            flat_tops: DEFAULT_FLAT_TOPS,
            soft_ledges: DEFAULT_SOFT_LEDGES,
            bump_height: DEFAULT_BUMP_HEIGHT,
        }
    }
}

impl TerrainSettings {
    fn sanitized(self) -> Self {
        Self {
            hill_size: self.hill_size.clamp(3.4, 11.0),
            flat_tops: self.flat_tops.clamp(0.0, 0.8),
            soft_ledges: self.soft_ledges.clamp(0.0, 1.0),
            bump_height: self.bump_height.clamp(0.5, 3.0),
        }
    }

    pub fn signature(self) -> [u64; 4] {
        let settings = self.sanitized();
        [
            settings.hill_size.to_bits(),
            settings.flat_tops.to_bits(),
            settings.soft_ledges.to_bits(),
            settings.bump_height.to_bits(),
        ]
    }
}

#[derive(Clone)]
pub struct TerrainData {
    pub resolution: usize,
    pub size: f32,
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub heights: Vec<f32>,
    pub normals: Vec<[f32; 3]>,
    pub surface_data: Vec<[f32; 4]>,
    pub surface_aux: Vec<[f32; 2]>,
    pub min_height: f32,
    pub max_height: f32,
    pub triangle_count: usize,
    pub generation_micros: u128,
}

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

struct ValueNoise2 {
    permutation: [u8; 512],
}

impl ValueNoise2 {
    fn new(seed: u32) -> Self {
        let mut permutation = [0_u8; 512];
        for (index, value) in permutation.iter_mut().take(256).enumerate() {
            *value = index as u8;
        }
        let mut state = seed.wrapping_mul(7919).wrapping_add(13);
        for index in (1..256).rev() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let swap_index = ((state as f64 / 4_294_967_296.0) * (index + 1) as f64) as usize;
            permutation.swap(index, swap_index);
        }
        for index in 0..256 {
            permutation[index + 256] = permutation[index];
        }
        Self { permutation }
    }

    fn lattice(&self, x: i64, z: i64) -> f64 {
        let x_index = x.rem_euclid(256) as usize;
        let z_index = z.rem_euclid(256) as usize;
        let index = (self.permutation[x_index] as usize + z_index) & 255;
        self.permutation[index] as f64 / 255.0
    }

    fn noise(&self, x: f64, z: f64) -> f64 {
        let x0 = x.floor() as i64;
        let z0 = z.floor() as i64;
        let fx = smooth_fraction(x - x0 as f64);
        let fz = smooth_fraction(z - z0 as f64);
        let top = lerp(self.lattice(x0, z0), self.lattice(x0 + 1, z0), fx);
        let bottom = lerp(self.lattice(x0, z0 + 1), self.lattice(x0 + 1, z0 + 1), fx);
        lerp(top, bottom, fz)
    }

    fn fbm(&self, x: f64, z: f64) -> f64 {
        let mut amplitude = 1.0;
        let mut frequency = 1.0;
        let mut value = 0.0;
        let mut weight = 0.0;
        for _ in 0..3 {
            value += self.noise(x * frequency, z * frequency) * amplitude;
            weight += amplitude;
            amplitude *= 0.45;
            frequency *= 2.0;
        }
        value / weight
    }
}

struct TerrainSampler {
    seed: u32,
    noise: ValueNoise2,
    hill_size: f64,
    mound_cache: HashMap<(i64, i64), Mound>,
}

impl TerrainSampler {
    fn new(seed: u32, settings: TerrainSettings) -> Self {
        let seed = if seed == 0 { 1 } else { seed };
        Self {
            seed,
            noise: ValueNoise2::new(seed),
            hill_size: settings.hill_size * WORLD_SCALE,
            mound_cache: HashMap::new(),
        }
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

    fn height(&mut self, x: f64, z: f64, settings: TerrainSettings) -> f64 {
        let x = x * WORLD_SCALE;
        let z = z * WORLD_SCALE;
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
                    mound_sum +=
                        mound.amplitude * (1.0 - smoothstep(settings.flat_tops, 1.0, distance));
                }
            }
        }

        let mound_field = 6.5 * (mound_sum / 6.5).tanh();
        let base_height = mound_field
            + (self.noise.fbm(x * 0.006 + 3.0, z * 0.006 + 8.0) - 0.5) * 5.0
            + (self.noise.noise(x * 0.045 + 11.0, z * 0.045) - 0.5) * 0.9
            + (self.noise.noise(x * 0.11, z * 0.11 + 3.0) - 0.5) * 0.3;
        let step_height = 1.5;
        let step_position = base_height / step_height;
        let lower_step = step_position.floor();
        let stepped_height =
            (lower_step + smoothstep(0.38, 0.62, step_position - lower_step)) * step_height;
        let height = lerp(base_height, stepped_height, settings.soft_ledges).max(-4.6) + 5.0;
        height.max(0.4) * settings.bump_height / WORLD_SCALE
    }

    fn surface_data(&self, x: f64, z: f64) -> [f32; 4] {
        let x = x * WORLD_SCALE;
        let z = z * WORLD_SCALE;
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
}

pub fn generate(seed: u32, chunk_x: i32, chunk_z: i32, settings: TerrainSettings) -> TerrainData {
    let started = Instant::now();
    let settings = settings.sanitized();
    let resolution = CHUNK_RESOLUTION;
    let side = resolution + 1;
    let padded_side = side + 4;
    let spacing = CHUNK_SIZE / resolution as f64;
    let mut sampler = TerrainSampler::new(seed, settings);
    let mut padded_heights = vec![0.0_f32; padded_side * padded_side];

    for row in 0..padded_side {
        let world_z = chunk_z as f64 * CHUNK_SIZE + (row as f64 - 2.0) * spacing;
        for column in 0..padded_side {
            let world_x = chunk_x as f64 * CHUNK_SIZE + (column as f64 - 2.0) * spacing;
            padded_heights[row * padded_side + column] =
                sampler.height(world_x, world_z, settings) as f32;
        }
    }

    let mut heights = Vec::with_capacity(side * side);
    let mut normals = Vec::with_capacity(side * side);
    let mut surface_data = Vec::with_capacity(side * side);
    let mut surface_aux = Vec::with_capacity(side * side);
    let mut min_height = f32::INFINITY;
    let mut max_height = f32::NEG_INFINITY;
    let light = [-0.45_f64, 0.62, -0.55];
    let light_length = (light[0] * light[0] + light[1] * light[1] + light[2] * light[2]).sqrt();
    let light = [
        light[0] / light_length,
        light[1] / light_length,
        light[2] / light_length,
    ];
    let shadow_side = resolution / SHADOW_STRIDE + 3;
    let mut shadow_samples = vec![0.0_f32; shadow_side * shadow_side];
    for shadow_row in 0..shadow_side {
        let grid_row = shadow_row as i64 * SHADOW_STRIDE as i64 - SHADOW_MARGIN as i64;
        let world_z = chunk_z as f64 * CHUNK_SIZE + grid_row as f64 * spacing;
        for shadow_column in 0..shadow_side {
            let grid_column = shadow_column as i64 * SHADOW_STRIDE as i64 - SHADOW_MARGIN as i64;
            let world_x = chunk_x as f64 * CHUNK_SIZE + grid_column as f64 * spacing;
            let terrain_height = sampler.height(world_x, world_z, settings);
            let mut in_shadow = false;
            for step in 1..=12 {
                let distance = step as f64 * 1.5 / WORLD_SCALE;
                let sample_x = world_x + light[0] * distance;
                let sample_z = world_z + light[2] * distance;
                let ray_height = terrain_height + light[1] * distance;
                if sampler.height(sample_x, sample_z, settings) > ray_height + 0.1 / WORLD_SCALE {
                    in_shadow = true;
                    break;
                }
            }
            shadow_samples[shadow_row * shadow_side + shadow_column] =
                if in_shadow { 1.0 } else { 0.0 };
        }
    }
    for row in 0..side {
        let world_z = chunk_z as f64 * CHUNK_SIZE + row as f64 * spacing;
        for column in 0..side {
            let world_x = chunk_x as f64 * CHUNK_SIZE + column as f64 * spacing;
            let index = (row + 2) * padded_side + column + 2;
            let height = padded_heights[index];
            let slope_x =
                (padded_heights[index + 1] - padded_heights[index - 1]) / (2.0 * spacing as f32);
            let slope_z = (padded_heights[index + padded_side]
                - padded_heights[index - padded_side])
                / (2.0 * spacing as f32);
            let inverse_length = (slope_x * slope_x + 1.0 + slope_z * slope_z).sqrt().recip();

            min_height = min_height.min(height);
            max_height = max_height.max(height);
            heights.push(height);
            normals.push([
                -slope_x * inverse_length,
                inverse_length,
                -slope_z * inverse_length,
            ]);

            let laplacian = padded_heights[index - 1]
                + padded_heights[index + 1]
                + padded_heights[index - padded_side]
                + padded_heights[index + padded_side]
                - 4.0 * height;
            let next_laplacian = padded_heights[index - 2]
                + padded_heights[index + 2]
                + padded_heights[index - 2 * padded_side]
                + padded_heights[index + 2 * padded_side]
                - 4.0 * height;
            let edge_curvature = ((-laplacian * 0.1).clamp(-0.2, 0.2)
                + (-next_laplacian * 0.015).clamp(-0.22, 0.22))
                * WORLD_SCALE as f32;
            let shadow = sample_shadow_grid(
                &shadow_samples,
                shadow_side,
                column as f64 / SHADOW_STRIDE as f64 + 1.0,
                row as f64 / SHADOW_STRIDE as f64 + 1.0,
            );
            let mut material = sampler.surface_data(world_x, world_z);
            material[3] = edge_curvature;
            surface_data.push(material);
            surface_aux.push([shadow, edge_curvature as f32]);
        }
    }

    TerrainData {
        resolution,
        size: CHUNK_SIZE as f32,
        chunk_x,
        chunk_z,
        heights,
        normals,
        surface_data,
        surface_aux,
        min_height,
        max_height,
        triangle_count: resolution * resolution * 2,
        generation_micros: started.elapsed().as_micros(),
    }
}

fn sample_shadow_grid(shadows: &[f32], side: usize, x: f64, z: f64) -> f32 {
    let x = x.clamp(0.0, side as f64 - 1.001);
    let z = z.clamp(0.0, side as f64 - 1.001);
    let x0 = x.floor() as usize;
    let z0 = z.floor() as usize;
    let tx = x - x0 as f64;
    let tz = z - z0 as f64;
    let top = shadows[z0 * side + x0] as f64
        + (shadows[z0 * side + x0 + 1] - shadows[z0 * side + x0]) as f64 * tx;
    let bottom = shadows[(z0 + 1) * side + x0] as f64
        + (shadows[(z0 + 1) * side + x0 + 1] - shadows[(z0 + 1) * side + x0]) as f64 * tx;
    (top + (bottom - top) * tz) as f32
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

fn smooth_fraction(value: f64) -> f64 {
    value * value * (3.0 - 2.0 * value)
}

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    if edge0 >= edge1 {
        return if value >= edge1 { 1.0 } else { 0.0 };
    }
    smooth_fraction(((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::{CHUNK_RESOLUTION, CHUNK_SIZE, TerrainSettings, generate};

    #[test]
    fn chunks_have_reference_dimensions_and_surface_channels() {
        let terrain = generate(11, 0, 0, TerrainSettings::default());
        let expected_samples = (CHUNK_RESOLUTION + 1) * (CHUNK_RESOLUTION + 1);
        assert_eq!(terrain.resolution, 128);
        assert_eq!(terrain.size, 32.0);
        assert_eq!(terrain.heights.len(), expected_samples);
        assert_eq!(terrain.normals.len(), expected_samples);
        assert_eq!(terrain.surface_data.len(), expected_samples);
        assert_eq!(terrain.surface_aux.len(), expected_samples);
        assert!(terrain.min_height >= 0.06);
        assert!(terrain.max_height > terrain.min_height);
        assert!(terrain.surface_data.iter().all(|channels| {
            channels[..3]
                .iter()
                .all(|channel| (0.0..=1.0).contains(channel))
                && channels[3].abs() <= 0.421
        }));
        assert!(
            terrain
                .surface_aux
                .iter()
                .all(|channels| (0.0..=1.0).contains(&channels[0]) && channels[1].abs() <= 0.421)
        );
        assert!(terrain.surface_aux.iter().any(|channels| channels[0] > 0.5));
    }

    #[test]
    fn adjacent_chunks_have_matching_heights_normals_and_surface_paint() {
        let settings = TerrainSettings::default();
        let center = generate(11, 0, 0, settings);
        let east = generate(11, 1, 0, settings);
        let north = generate(11, 0, -1, settings);
        let side = CHUNK_RESOLUTION + 1;
        for row in 0..side {
            let center_index = row * side + CHUNK_RESOLUTION;
            let east_index = row * side;
            assert_eq!(center.heights[center_index], east.heights[east_index]);
            assert_eq!(center.normals[center_index], east.normals[east_index]);
            assert_eq!(
                center.surface_data[center_index],
                east.surface_data[east_index]
            );
            assert_eq!(
                center.surface_aux[center_index],
                east.surface_aux[east_index]
            );
        }
        for column in 0..side {
            let center_index = column;
            let north_index = CHUNK_RESOLUTION * side + column;
            assert_eq!(center.heights[center_index], north.heights[north_index]);
            assert_eq!(center.normals[center_index], north.normals[north_index]);
            assert_eq!(
                center.surface_data[center_index],
                north.surface_data[north_index]
            );
            assert_eq!(
                center.surface_aux[center_index],
                north.surface_aux[north_index]
            );
        }
        assert_eq!(center.size, CHUNK_SIZE as f32);
    }

    #[test]
    fn terrain_controls_change_shape_deterministically() {
        let baseline = generate(11, 0, 0, TerrainSettings::default());
        let changed = generate(
            11,
            0,
            0,
            TerrainSettings {
                hill_size: 90.0,
                flat_tops: 0.7,
                soft_ledges: 0.9,
                bump_height: 2.0,
            },
        );
        assert_ne!(baseline.heights, changed.heights);
        assert!(changed.max_height > baseline.max_height);
        assert_eq!(
            baseline.heights,
            generate(11, 0, 0, TerrainSettings::default()).heights
        );
    }
}
