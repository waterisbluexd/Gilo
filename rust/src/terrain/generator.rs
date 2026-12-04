use std::time::Instant;

pub use super::biomes::biome_settings::TerrainSettings;
use super::{
    biomes::{self, biome_blending::normalized_weights_into, biome_settings::BiomeFields},
    noise::ValueNoise2,
};

pub const DEFAULT_CHUNK_RESOLUTION: usize = 128;
pub const DEFAULT_CHUNK_SIZE: f64 = 32.0;
pub const MIN_CHUNK_RESOLUTION: usize = 1;
pub const MAX_CHUNK_RESOLUTION: usize = 512;
pub const MIN_CHUNK_SIZE: f64 = 1.0;
pub const MAX_CHUNK_SIZE: f64 = 512.0;
const WORLD_SCALE: f64 = 10.0;
const SHADOW_STRIDE: usize = 4;
const SHADOW_MARGIN: usize = 2;
const SHADOW_RAY_STEPS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChunkConfig {
    pub size: f64,
    pub resolution: usize,
}

impl Default for ChunkConfig {
    fn default() -> Self {
        Self {
            size: DEFAULT_CHUNK_SIZE,
            resolution: DEFAULT_CHUNK_RESOLUTION,
        }
    }
}

impl ChunkConfig {
    pub fn sanitized(self) -> Self {
        Self {
            size: if self.size.is_finite() {
                self.size.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE)
            } else {
                DEFAULT_CHUNK_SIZE
            },
            resolution: self
                .resolution
                .clamp(MIN_CHUNK_RESOLUTION, MAX_CHUNK_RESOLUTION),
        }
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
    pub appearance: Vec<[f32; 4]>,
    pub min_height: f32,
    pub max_height: f32,
    pub triangle_count: usize,
    pub generation_micros: u128,
}

struct WorldSampler {
    noise: ValueNoise2,
    biome_generators: Vec<Box<dyn biomes::BiomeGenerator>>,
    weights: Vec<f64>,
    last_weight_fields: Option<BiomeFields>,
}

impl WorldSampler {
    fn new(seed: u32, settings: &TerrainSettings) -> Self {
        Self {
            noise: ValueNoise2::new(if seed == 0 { 1 } else { seed }),
            biome_generators: settings
                .biomes
                .iter()
                .map(|biome| biomes::create_generator(seed, biome))
                .collect(),
            weights: Vec::with_capacity(settings.biomes.len()),
            last_weight_fields: None,
        }
    }

    fn prepare_weights(&mut self, settings: &TerrainSettings, fields: BiomeFields) {
        if self.last_weight_fields != Some(fields) {
            normalized_weights_into(&settings.biomes, fields, &mut self.weights);
            self.last_weight_fields = Some(fields);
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

    fn surface_data(
        &mut self,
        x: f64,
        z: f64,
        settings: &TerrainSettings,
        weights: &[f64],
    ) -> [f32; 4] {
        let mut result = [0.0_f32; 4];
        let mut total = 0.0_f64;
        for (index, (biome, weight)) in settings
            .biomes
            .iter()
            .zip(weights.iter().copied())
            .enumerate()
        {
            if weight <= 0.0 {
                continue;
            }
            if biome.enabled {
                let data = self.biome_generators[index].surface_data(x, z);
                for channel in 0..4 {
                    result[channel] += data[channel] * weight as f32;
                }
                total += weight;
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
        weights: &[f64],
        surface: [f32; 4],
        normal: [f32; 3],
        shadow: f32,
        height: f32,
        edge_curvature: f32,
    ) -> [f32; 4] {
        let mut color = [0.0_f32; 3];
        let mut rock_weight = 0.0_f32;
        let mut total_weight = 0.0_f32;
        for (biome, biome_weight) in settings.biomes.iter().zip(weights.iter().copied()) {
            let biome_weight = biome_weight as f32;
            if biome_weight <= 0.0 {
                continue;
            }
            let appearance = biome.appearance;
            let variation = biome.surface_variation_influence as f32;
            let gold_signal = (surface[0] - 0.5) * 1.1 * variation
                + ((height - 0.35) * 0.6).clamp(-0.3, 0.3)
                + edge_curvature.clamp(-0.2, 0.2);
            let golden_coverage = match &biome.profile {
                super::biomes::biome_settings::BiomeProfile::FlatMeadow(profile) => {
                    profile.golden_coverage as f32
                }
            };
            let gold_threshold = 0.35 - golden_coverage * 0.7;
            let gold_weight =
                smoothstep(gold_threshold - 0.045, gold_threshold + 0.045, gold_signal);
            let ground = mix_color(appearance.base, appearance.secondary, gold_weight);
            let green_shadow =
                (1.0 - gold_weight) * (1.0 - smoothstep(-0.18, -0.10, edge_curvature)) * 0.8;
            let shadow_weight = (shadow * 0.35 + green_shadow).clamp(0.0, 0.85);
            let lit_ground = mix_color(ground, appearance.shadow, shadow_weight);
            let highlight_weight = smoothstep(0.975, 0.995, surface[1])
                * normal[1].clamp(0.0, 1.0)
                * (1.0 - shadow * 0.5);
            let ground_color = mix_color(lit_ground, appearance.highlight, highlight_weight);

            let (rock_base, rock_secondary) = match &biome.profile {
                super::biomes::biome_settings::BiomeProfile::FlatMeadow(profile) => {
                    (profile.rock_base_color, profile.rock_secondary_color)
                }
            };
            let rock_color = mix_color(
                rock_base,
                rock_secondary,
                smoothstep(0.45, 0.55, surface[2]),
            );
            let rock_threshold = 0.84 + (surface[1] - 0.5) * 0.06;
            let rock_mix =
                1.0 - smoothstep(rock_threshold - 0.035, rock_threshold + 0.035, normal[1]);
            let biome_color = mix_color(ground_color, rock_color, rock_mix);
            for channel in 0..3 {
                color[channel] += biome_color[channel] * biome_weight;
            }
            rock_weight += rock_mix * biome_weight;
            total_weight += biome_weight;
        }
        if total_weight < 1.0 {
            let fallback = settings
                .biomes
                .first()
                .map(|biome| biome.appearance.base)
                .unwrap_or([0.3451, 0.6314, 0.1804, 1.0]);
            for channel in 0..3 {
                color[channel] += fallback[channel] * (1.0 - total_weight);
            }
        }
        [color[0], color[1], color[2], rock_weight.clamp(0.0, 1.0)]
    }
}

pub fn generate(seed: u32, chunk_x: i32, chunk_z: i32, settings: &TerrainSettings) -> TerrainData {
    generate_with_config(seed, chunk_x, chunk_z, settings, ChunkConfig::default())
}

pub fn generate_with_config(
    seed: u32,
    chunk_x: i32,
    chunk_z: i32,
    settings: &TerrainSettings,
    config: ChunkConfig,
) -> TerrainData {
    let started = Instant::now();
    let settings = settings.clone().sanitized();
    let config = config.sanitized();
    let resolution = config.resolution;
    let side = resolution + 1;
    let padded_side = side + 4;
    let spacing = config.size / resolution as f64;
    let origin_x = chunk_x as f64 * config.size - config.size * 0.5;
    let origin_z = chunk_z as f64 * config.size - config.size * 0.5;
    let mut sampler = WorldSampler::new(seed, &settings);
    let mut padded_heights = vec![0.0_f32; padded_side * padded_side];
    let biome_count = settings.biomes.len();
    let mut vertex_weights = vec![0.0_f64; side * side * biome_count];

    for row in 0..padded_side {
        let world_z = origin_z + (row as f64 - 2.0) * spacing;
        for column in 0..padded_side {
            let world_x = origin_x + (column as f64 - 2.0) * spacing;
            padded_heights[row * padded_side + column] =
                sampler.height(world_x, world_z, &settings) as f32;
            if (2..side + 2).contains(&row) && (2..side + 2).contains(&column) {
                let vertex_index = (row - 2) * side + column - 2;
                let weight_start = vertex_index * biome_count;
                vertex_weights[weight_start..weight_start + biome_count]
                    .copy_from_slice(&sampler.weights);
            }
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
        let world_z = origin_z + grid_row as f64 * spacing;
        for shadow_column in 0..shadow_side {
            let grid_column = shadow_column as i64 * SHADOW_STRIDE as i64 - SHADOW_MARGIN as i64;
            let world_x = origin_x + grid_column as f64 * spacing;
            let terrain_height = sampler.height(world_x, world_z, &settings);
            let mut in_shadow = false;
            for step in 1..=SHADOW_RAY_STEPS {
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
        let world_z = origin_z + row as f64 * spacing;
        for column in 0..side {
            let world_x = origin_x + column as f64 * spacing;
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
                (column as f64 + SHADOW_MARGIN as f64) / SHADOW_STRIDE as f64,
                (row as f64 + SHADOW_MARGIN as f64) / SHADOW_STRIDE as f64,
            );
            let weight_start = (row * side + column) * biome_count;
            let weights = &vertex_weights[weight_start..weight_start + biome_count];
            let mut material = sampler.surface_data(world_x, world_z, &settings, weights);
            material[3] = edge_curvature;
            appearance.push(sampler.appearance(
                &settings,
                weights,
                material,
                normal,
                shadow,
                height,
                edge_curvature,
            ));
            surface_data.push(material);
            surface_aux.push([shadow, edge_curvature]);
        }
    }

    TerrainData {
        resolution,
        size: config.size as f32,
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

fn mix_color(start: [f32; 4], end: [f32; 4], weight: f32) -> [f32; 4] {
    [
        mix(start[0], end[0], weight),
        mix(start[1], end[1], weight),
        mix(start[2], end[2], weight),
        mix(start[3], end[3], weight),
    ]
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::{
        ChunkConfig, DEFAULT_CHUNK_RESOLUTION, DEFAULT_CHUNK_SIZE, TerrainSettings, WorldSampler,
        generate, generate_with_config,
    };
    use crate::terrain::biomes::biome_settings::{BiomeAppearance, BiomeFields, BiomeProfile};
    use crate::terrain::biomes::flat_meadow::settings::FlatMeadowSettings;

    #[test]
    fn chunks_have_reference_dimensions_and_surface_channels() {
        let terrain = generate(11, 0, 0, &TerrainSettings::default());
        let expected_samples = (DEFAULT_CHUNK_RESOLUTION + 1) * (DEFAULT_CHUNK_RESOLUTION + 1);
        assert_eq!(terrain.resolution, 128);
        assert_eq!(terrain.size, DEFAULT_CHUNK_SIZE as f32);
        assert_eq!(terrain.heights.len(), expected_samples);
        assert_eq!(terrain.normals.len(), expected_samples);
        assert_eq!(terrain.surface_data.len(), expected_samples);
        assert_eq!(terrain.surface_aux.len(), expected_samples);
        assert_eq!(terrain.appearance.len(), expected_samples);
        assert!(terrain.min_height > -2.0);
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
        assert!(terrain.max_height - terrain.min_height > 0.5);
        assert!(terrain.max_height - terrain.min_height < 6.0);
    }

    #[test]
    fn adjacent_chunks_have_matching_heights_normals_and_surface_paint() {
        let settings = TerrainSettings::default();
        let center = generate(11, 0, 0, &settings);
        let east = generate(11, 1, 0, &settings);
        let north = generate(11, 0, -1, &settings);
        let side = DEFAULT_CHUNK_RESOLUTION + 1;
        for row in 0..side {
            let center_index = row * side + DEFAULT_CHUNK_RESOLUTION;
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
            let north_index = DEFAULT_CHUNK_RESOLUTION * side + column;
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
        assert_eq!(center.size, DEFAULT_CHUNK_SIZE as f32);
    }

    #[test]
    fn configured_chunks_use_requested_dimensions_and_share_edges_at_signed_coords() {
        let settings = TerrainSettings::default();
        for config in [
            ChunkConfig {
                size: 12.5,
                resolution: 8,
            },
            ChunkConfig {
                size: 47.0,
                resolution: 31,
            },
        ] {
            let west = generate_with_config(23, -3, 2, &settings, config);
            let east = generate_with_config(23, -2, 2, &settings, config);
            let north = generate_with_config(23, -3, 1, &settings, config);
            let side = config.resolution + 1;
            assert_eq!(west.resolution, config.resolution);
            assert_eq!(west.size, config.size as f32);
            assert_eq!(west.heights.len(), side * side);

            for row in 0..side {
                let west_edge = row * side + config.resolution;
                let east_edge = row * side;
                assert_eq!(west.heights[west_edge], east.heights[east_edge]);
                assert_eq!(west.normals[west_edge], east.normals[east_edge]);
            }
            for column in 0..side {
                let south_edge = column;
                let north_edge = config.resolution * side + column;
                assert_eq!(west.heights[south_edge], north.heights[north_edge]);
                assert_eq!(west.normals[south_edge], north.normals[north_edge]);
            }
        }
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
        changed.biomes[0].profile = BiomeProfile::FlatMeadow(FlatMeadowSettings {
            broad_variation_strength: 1.1,
            ..FlatMeadowSettings::default()
        });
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

    #[test]
    fn base_elevation_is_added_under_full_biome_coverage() {
        let baseline = TerrainSettings::default();
        let mut elevated = baseline.clone();
        elevated.base.elevation += 3.25;
        let mut baseline_sampler = WorldSampler::new(11, &baseline);
        let mut elevated_sampler = WorldSampler::new(11, &elevated);

        let baseline_height = baseline_sampler.height(4.5, -2.25, &baseline);
        let elevated_height = elevated_sampler.height(4.5, -2.25, &elevated);

        assert!((elevated_height - baseline_height - 3.25).abs() < 1e-10);
    }

    #[test]
    fn biome_height_influence_scales_its_contribution() {
        let influenced = TerrainSettings::default();
        let mut base_only = influenced.clone();
        base_only.biomes[0].height_influence = 0.0;
        let mut influenced_sampler = WorldSampler::new(11, &influenced);
        let mut base_sampler = WorldSampler::new(11, &base_only);

        let influenced_height = influenced_sampler.height(4.5, -2.25, &influenced);
        let base_height = base_sampler.height(4.5, -2.25, &base_only);

        assert!((influenced_height - base_height).abs() > 1e-4);
    }

    #[test]
    fn base_elevation_variation_changes_height_under_full_biome_coverage() {
        let baseline = TerrainSettings::default();
        let mut varied = baseline.clone();
        varied.base.elevation_variation = 12.0;
        let mut baseline_sampler = WorldSampler::new(11, &baseline);
        let mut varied_sampler = WorldSampler::new(11, &varied);

        let baseline_height = baseline_sampler.height(4.5, -2.25, &baseline);
        let varied_height = varied_sampler.height(4.5, -2.25, &varied);

        assert!((varied_height - baseline_height).abs() > 0.01);
    }

    #[test]
    fn biome_appearance_colors_blend_at_region_boundaries() {
        let mut settings = TerrainSettings::default();
        let mut low = settings.biomes[0].clone();
        low.threshold_max = 0.5;
        low.appearance = BiomeAppearance {
            base: [0.2, 0.3, 0.4, 1.0],
            secondary: [0.2, 0.3, 0.4, 1.0],
            highlight: [0.2, 0.3, 0.4, 1.0],
            shadow: [0.2, 0.3, 0.4, 1.0],
        };
        let mut high = low.clone();
        high.threshold_min = 0.5;
        high.threshold_max = 1.0;
        high.appearance = BiomeAppearance {
            base: [0.8, 0.7, 0.6, 1.0],
            secondary: [0.8, 0.7, 0.6, 1.0],
            highlight: [0.8, 0.7, 0.6, 1.0],
            shadow: [0.8, 0.7, 0.6, 1.0],
        };
        settings.biomes = vec![low, high];
        let fields = BiomeFields {
            elevation: 0.5,
            erosion: 0.0,
            temperature: 0.0,
            humidity: 0.0,
        };
        let mut sampler = WorldSampler::new(11, &settings);
        sampler.prepare_weights(&settings, fields);
        let weights = sampler.weights.clone();

        let color = sampler.appearance(
            &settings,
            &weights,
            [0.5; 4],
            [0.0, 1.0, 0.0],
            0.0,
            0.35,
            0.0,
        );

        assert!((color[0] - 0.5).abs() < 1e-6);
        assert!((color[1] - 0.5).abs() < 1e-6);
        assert!((color[2] - 0.5).abs() < 1e-6);
        assert_eq!(color[3], 0.0);
    }

    #[test]
    fn steep_surfaces_use_the_biome_owned_rock_palette() {
        let settings = TerrainSettings::default();
        let mut sampler = WorldSampler::new(11, &settings);
        let fields = BiomeFields {
            elevation: 0.5,
            erosion: 0.0,
            temperature: 0.0,
            humidity: 0.0,
        };
        sampler.prepare_weights(&settings, fields);

        let color = sampler.appearance(
            &settings,
            &sampler.weights,
            [0.5, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            0.0,
            0.35,
            0.0,
        );

        let super::super::biomes::biome_settings::BiomeProfile::FlatMeadow(profile) =
            &settings.biomes[0].profile;
        assert!(color[3] > 0.99);
        assert!((color[0] - profile.rock_base_color[0]).abs() < 1e-6);
        assert!((color[1] - profile.rock_base_color[1]).abs() < 1e-6);
        assert!((color[2] - profile.rock_base_color[2]).abs() < 1e-6);
    }
}
