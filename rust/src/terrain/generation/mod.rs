mod config;
mod height;
mod normals;
mod sampler;
mod shadows;
mod surface;
mod trees;

#[allow(unused_imports)]
pub use config::{
    ChunkConfig, DEFAULT_CHUNK_RESOLUTION, DEFAULT_CHUNK_SIZE, MAX_CHUNK_RESOLUTION,
    MAX_CHUNK_SIZE, MIN_CHUNK_RESOLUTION, MIN_CHUNK_SIZE, TerrainData, TerrainSettings,
    TreeInstance,
};

use std::time::Instant;

use height::sample_height_grid;
use normals::edge_curvature_from_grid;
use sampler::WorldSampler;
use shadows::{build_shadow_grid, sample_shadow_grid};
use trees::generate_trees;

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
    let biome_count = settings.biomes.len();
    let (padded_heights, vertex_weights) = sample_height_grid(
        &mut sampler,
        &settings,
        origin_x,
        origin_z,
        spacing,
        resolution,
        padded_side,
        biome_count,
    );
    let (shadow_samples, shadow_side) = build_shadow_grid(
        &mut sampler,
        &settings,
        origin_x,
        origin_z,
        spacing,
        resolution,
    );

    let mut heights = Vec::with_capacity(side * side);
    let mut normals = Vec::with_capacity(side * side);
    let mut surface_data = Vec::with_capacity(side * side);
    let mut surface_aux = Vec::with_capacity(side * side);
    let mut appearance = Vec::with_capacity(side * side);
    let mut min_height = f32::INFINITY;
    let mut max_height = f32::NEG_INFINITY;

    for row in 0..side {
        let world_z = origin_z + row as f64 * spacing;
        for column in 0..side {
            let world_x = origin_x + column as f64 * spacing;
            let index = (row + 2) * padded_side + column + 2;
            let height = padded_heights[index];

            // Compute smooth normal from the continuous height function using the
            // sampler. Finite differences on the coarse height grid produce faceted
            // normals at low LOD; sampling the analytic height function gives smooth
            // normals at any resolution.
            let epsilon = spacing * 0.25;
            let h_dx = (sampler.height(world_x + epsilon, world_z, &settings)
                - sampler.height(world_x - epsilon, world_z, &settings))
                / (2.0 * epsilon);
            let h_dz = (sampler.height(world_x, world_z + epsilon, &settings)
                - sampler.height(world_x, world_z - epsilon, &settings))
                / (2.0 * epsilon);
            let inverse_length = (h_dx * h_dx + 1.0 + h_dz * h_dz).sqrt().recip();
            let normal = [
                (-h_dx as f32) * (inverse_length as f32),
                inverse_length as f32,
                (-h_dz as f32) * (inverse_length as f32),
            ];

            min_height = min_height.min(height);
            max_height = max_height.max(height);
            heights.push(height);
            normals.push(normal);

            let shadow = sample_shadow_grid(
                &shadow_samples,
                shadow_side,
                (column as f64 + shadows::SHADOW_MARGIN as f64) / shadows::SHADOW_STRIDE as f64,
                (row as f64 + shadows::SHADOW_MARGIN as f64) / shadows::SHADOW_STRIDE as f64,
            );
            let weight_start = (row * side + column) * biome_count;
            let weights = &vertex_weights[weight_start..weight_start + biome_count];
            let mut material = sampler.surface_data(world_x, world_z, &settings, weights);
            material[3] = edge_curvature_from_grid(&padded_heights, padded_side, index, spacing);
            appearance.push(sampler.appearance(
                &settings,
                weights,
                material,
                normal,
                shadow,
                height,
                edge_curvature_from_grid(&padded_heights, padded_side, index, spacing),
            ));
            surface_data.push(material);
            surface_aux.push([
                shadow,
                edge_curvature_from_grid(&padded_heights, padded_side, index, spacing),
            ]);
        }
    }

    let trees = generate_trees(
        seed,
        chunk_x,
        chunk_z,
        &settings,
        &heights,
        &normals,
        &vertex_weights,
        biome_count,
        config.size as f32,
        resolution,
    );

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
        trees,
    }
}

#[cfg(test)]
mod tests;
