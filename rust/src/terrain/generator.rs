use std::time::Instant;

pub use super::biomes::biome_settings::TerrainSettings;
use super::{
    biomes::{self, biome_blending::normalized_weights, biome_settings::BiomeFields},
    noise::ValueNoise2,
};

pub const CHUNK_RESOLUTION: usize = 128;
pub const CHUNK_SIZE: f64 = 32.0;
const WORLD_SCALE: f64 = 10.0;
const SHADOW_STRIDE: usize = 2;
const SHADOW_MARGIN: usize = 2;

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
    pub appearance: Vec<[f32; 4]>,
    pub min_height: f32,
    pub max_height: f32,
    pub triangle_count: usize,
    pub generation_micros: u128,
}

struct WorldSampler {
    noise: ValueNoise2,
    biome_generators: Vec<Option<Box<dyn biomes::BiomeGenerator>>>,
}

impl WorldSampler {
    fn new(seed: u32, settings: &TerrainSettings) -> Self {
        Self {
            noise: ValueNoise2::new(if seed == 0 { 1 } else { seed }),
            biome_generators: settings
                .biomes
                .iter()
                .map(|biome| biomes::create_generator(&biome.identifier, seed, biome))
                .collect(),
        }
    }

    fn fields(&self, x: f64, z: f64, settings: &TerrainSettings) -> BiomeFields {
        let base = settings.base.sanitized();
        let elevation = self.noise.fbm(x * base.noise_scale, z * base.noise_scale);
        BiomeFields {
            elevation,
            erosion: 0.0,
            temperature: 0.0,
            humidity: 0.0,
        }
    }

    fn height(&mut self, x: f64, z: f64, settings: &TerrainSettings) -> f64 {
        let fields = self.fields(x, z, settings);
        let weights = normalized_weights(&settings.biomes, fields);
        let base_height =
            settings.base.elevation + (fields.elevation - 0.5) * settings.base.elevation_variation;
        let mut height = 0.0;
        let mut total_weight = 0.0;
        for (index, (biome, weight)) in settings.biomes.iter().zip(weights).enumerate() {
            if weight <= 0.0 {
                continue;
            }
            if let Some(generator) = self.biome_generators[index].as_mut() {
                if biome.enabled {
                    let profile = generator.height(x, z);
                    height += profile * weight;
                    total_weight += weight;
                }
            }
        }
        height + base_height * (1.0 - total_weight)
    }

    fn surface_data(&mut self, x: f64, z: f64, settings: &TerrainSettings) -> [f32; 4] {
        let weights = normalized_weights(&settings.biomes, self.fields(x, z, settings));
        let mut result = [0.0_f32; 4];
        let mut total = 0.0_f64;
        for (index, (biome, weight)) in settings.biomes.iter().zip(weights).enumerate() {
            if weight <= 0.0 {
                continue;
            }
            if let Some(generator) = self.biome_generators[index].as_mut() {
                if biome.enabled {
                    let data = generator.surface_data(x, z);
                    for channel in 0..4 {
                        result[channel] += data[channel] * weight as f32;
                    }
                    total += weight;
                }
            }
        }
        if total < 1.0 {
            result[0] += 0.5 * (1.0 - total) as f32;
        }
        result
    }

    fn appearance(
        &self,
        settings: &TerrainSettings,
        fields: BiomeFields,
        surface: [f32; 4],
        normal: [f32; 3],
        shadow: f32,
    ) -> [f32; 4] {
        let weights = normalized_weights(&settings.biomes, fields);
        let mut tint = [1.0_f32; 4];
        let mut total_weight = 0.0_f32;
        for (biome, weight) in settings.biomes.iter().zip(weights) {
            let weight = weight as f32;
            if weight <= 0.0 {
                continue;
            }
            let appearance = biome.appearance;
            let secondary_weight =
                (surface[0] * biome.surface_variation_influence as f32).clamp(0.0, 1.0);
            let highlight_weight = normal[1].clamp(0.0, 1.0) * (1.0 - shadow * 0.5);
            for channel in 0..4 {
                let base = mix(
                    appearance.base[channel],
                    appearance.secondary[channel],
                    secondary_weight,
                );
                let lit = mix(appearance.shadow[channel], base, 1.0 - shadow);
                let color = mix(lit, appearance.highlight[channel], highlight_weight);
                tint[channel] += (color - 1.0) * weight;
            }
            total_weight += weight;
        }
        if total_weight == 0.0 { [1.0; 4] } else { tint }
    }
}

pub fn generate(seed: u32, chunk_x: i32, chunk_z: i32, settings: &TerrainSettings) -> TerrainData {
    let started = Instant::now();
    let settings = settings.clone().sanitized();
    let resolution = CHUNK_RESOLUTION;
    let side = resolution + 1;
    let padded_side = side + 4;
    let spacing = CHUNK_SIZE / resolution as f64;
    let mut sampler = WorldSampler::new(seed, &settings);
    let mut padded_heights = vec![0.0_f32; padded_side * padded_side];

    for row in 0..padded_side {
        let world_z = chunk_z as f64 * CHUNK_SIZE + (row as f64 - 2.0) * spacing;
        for column in 0..padded_side {
            let world_x = chunk_x as f64 * CHUNK_SIZE + (column as f64 - 2.0) * spacing;
            padded_heights[row * padded_side + column] =
                sampler.height(world_x, world_z, &settings) as f32;
        }
    }

    let mut heights = Vec::with_capacity(side * side);
    let mut normals = Vec::with_capacity(side * side);
    let mut surface_data = Vec::with_capacity(side * side);
    let mut surface_aux = Vec::with_capacity(side * side);
    let mut appearance = Vec::with_capacity(side * side);
    let mut min_height = f32::INFINITY;
    let mut max_height = f32::NEG_INFINITY;
    let light = normalize([-0.45_f64, 0.62, -0.55]);
    let shadow_side = resolution / SHADOW_STRIDE + 3;
    let mut shadow_samples = vec![0.0_f32; shadow_side * shadow_side];
    for shadow_row in 0..shadow_side {
        let grid_row = shadow_row as i64 * SHADOW_STRIDE as i64 - SHADOW_MARGIN as i64;
        let world_z = chunk_z as f64 * CHUNK_SIZE + grid_row as f64 * spacing;
        for shadow_column in 0..shadow_side {
            let grid_column = shadow_column as i64 * SHADOW_STRIDE as i64 - SHADOW_MARGIN as i64;
            let world_x = chunk_x as f64 * CHUNK_SIZE + grid_column as f64 * spacing;
            let terrain_height = sampler.height(world_x, world_z, &settings);
            let mut in_shadow = false;
            for step in 1..=12 {
                let distance = step as f64 * 1.5 / WORLD_SCALE;
                let sample_x = world_x + light[0] * distance;
                let sample_z = world_z + light[2] * distance;
                let ray_height = terrain_height + light[1] * distance;
                if sampler.height(sample_x, sample_z, &settings) > ray_height + 0.1 / WORLD_SCALE {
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
            let normal = [
                -slope_x * inverse_length,
                inverse_length,
                -slope_z * inverse_length,
            ];

            min_height = min_height.min(height);
            max_height = max_height.max(height);
            heights.push(height);
            normals.push(normal);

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
            let mut material = sampler.surface_data(world_x, world_z, &settings);
            material[3] = edge_curvature;
            let fields = sampler.fields(world_x, world_z, &settings);
            appearance.push(sampler.appearance(&settings, fields, material, normal, shadow));
            surface_data.push(material);
            surface_aux.push([shadow, edge_curvature]);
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
        appearance,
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

fn normalize(vector: [f64; 3]) -> [f64; 3] {
    let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
    [vector[0] / length, vector[1] / length, vector[2] / length]
}

fn mix(start: f32, end: f32, weight: f32) -> f32 {
    start + (end - start) * weight
}

#[cfg(test)]
mod tests {
    use super::{CHUNK_RESOLUTION, CHUNK_SIZE, TerrainSettings, generate};

    #[test]
    fn chunks_have_reference_dimensions_and_surface_channels() {
        let terrain = generate(11, 0, 0, &TerrainSettings::default());
        let expected_samples = (CHUNK_RESOLUTION + 1) * (CHUNK_RESOLUTION + 1);
        assert_eq!(terrain.resolution, 128);
        assert_eq!(terrain.size, 32.0);
        assert_eq!(terrain.heights.len(), expected_samples);
        assert_eq!(terrain.normals.len(), expected_samples);
        assert_eq!(terrain.surface_data.len(), expected_samples);
        assert_eq!(terrain.surface_aux.len(), expected_samples);
        assert_eq!(terrain.appearance.len(), expected_samples);
        assert!(terrain.min_height >= 0.06);
        assert!(terrain.max_height > terrain.min_height);
        assert!(terrain.surface_data.iter().all(|channels| {
            channels[..3]
                .iter()
                .all(|channel| (0.0..=1.0).contains(channel))
                && channels[3].abs() <= 0.421
        }));
        assert!(
            terrain.surface_aux.iter().all(|channels| {
                (0.0..=1.0).contains(&channels[0]) && channels[1].abs() <= 0.421
            })
        );
        assert!(terrain.surface_aux.iter().any(|channels| channels[0] > 0.5));
    }

    #[test]
    fn adjacent_chunks_have_matching_heights_normals_and_surface_paint() {
        let settings = TerrainSettings::default();
        let center = generate(11, 0, 0, &settings);
        let east = generate(11, 1, 0, &settings);
        let north = generate(11, 0, -1, &settings);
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
            assert_eq!(center.appearance[center_index], east.appearance[east_index]);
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
            assert_eq!(
                center.appearance[center_index],
                north.appearance[north_index]
            );
        }
        assert_eq!(center.size, CHUNK_SIZE as f32);
    }

    #[test]
    fn biome_settings_are_deterministic_and_affect_generation_signature() {
        let baseline = TerrainSettings::default();
        let baseline_terrain = generate(11, 0, 0, &baseline);
        assert_eq!(
            baseline_terrain.heights,
            generate(11, 0, 0, &baseline).heights
        );

        let mut changed = baseline.clone();
        changed.biomes[0].flat_meadow.hill_size = 11.0;
        assert_ne!(baseline.signature(), changed.signature());
        assert_ne!(
            baseline_terrain.heights,
            generate(11, 0, 0, &changed).heights
        );

        let mut changed_threshold = baseline.clone();
        changed_threshold.biomes[0].threshold_min = 0.35;
        assert_ne!(baseline.signature(), changed_threshold.signature());

        let mut changed_appearance = baseline.clone();
        changed_appearance.biomes[0].appearance.base = [0.3, 0.8, 0.2, 1.0];
        assert_ne!(
            baseline_terrain.appearance,
            generate(11, 0, 0, &changed_appearance).appearance
        );
        assert_ne!(baseline.signature(), changed_appearance.signature());
    }
}
