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
    MAX_CHUNK_SIZE, MIN_CHUNK_RESOLUTION, MIN_CHUNK_SIZE, StageTimings, TerrainData,
    TerrainSettings, TreeInstance,
};

use std::time::Instant;

pub(crate) use height::sample_height_grid;
pub(crate) use normals::edge_curvature_from_grid;
pub(crate) use sampler::WorldSampler;
use shadows::{build_shadow_grid, sample_shadow_grid};
use trees::{TreeTimings, generate_trees};

pub fn generate(seed: u32, chunk_x: i32, chunk_z: i32, settings: &TerrainSettings) -> TerrainData {
    generate_with_config(
        seed,
        chunk_x,
        chunk_z,
        settings,
        ChunkConfig::default(),
        false,
    )
}

pub fn generate_with_config(
    seed: u32,
    chunk_x: i32,
    chunk_z: i32,
    settings: &TerrainSettings,
    config: ChunkConfig,
    profile: bool,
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

    let mut timings = StageTimings::default();

    if profile {
        let h_started = Instant::now();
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
        timings.height_micros = h_started.elapsed().as_micros();

        let s_started = Instant::now();
        let (shadow_samples, shadow_side) = build_shadow_grid(
            &mut sampler,
            &settings,
            origin_x,
            origin_z,
            spacing,
            resolution,
        );
        timings.shadow_grid_micros = s_started.elapsed().as_micros();

        let min_x = origin_x;
        let max_x = origin_x + config.size;
        let min_z = origin_z;
        let max_z = origin_z + config.size;
        let radius = settings.forest.shadow_radius;
        let mut tree_prof = Some(TreeTimings::default());
        let t_started = Instant::now();
        let shadow_trees = generate_trees(
            seed,
            min_x - radius,
            max_x + radius,
            min_z - radius,
            max_z + radius,
            &settings,
            &mut sampler,
            &mut tree_prof,
        );
        timings.tree_placement_micros = t_started.elapsed().as_micros();
        let tree_prof = tree_prof.unwrap_or_default();
        let tree_forest_density_micros = tree_prof.forest_density_micros.as_micros();
        let tree_patch_noise_micros = tree_prof.patch_noise_micros.as_micros();
        let tree_biome_field_micros = tree_prof.biome_field_micros.as_micros();
        let tree_placement_prob_micros = tree_prof.placement_prob_micros.as_micros();
        let tree_terrain_height_micros = tree_prof.terrain_height_micros.as_micros();
        let tree_variant_scale_micros = tree_prof.variant_scale_micros.as_micros();
        let tree_loop_total_micros = tree_prof.loop_total.as_micros();
        let tree_hashing_early_reject_micros = tree_prof.hashing_early_reject.as_micros();
        let tree_unaccounted_micros = tree_prof.unaccounted.as_micros();
        let tree_candidates = tree_prof.candidates;
        let tree_accepted = tree_prof.accepted;
        let tree_underwater_rejected = tree_prof.underwater_rejected;

        let ts_started = Instant::now();
        let mut tree_shadow = vec![0.0_f32; side * side];
        let darkness = settings.forest.shadow_darkness as f32;
        if radius > 0.0 && darkness > 0.0 {
            for tree in &shadow_trees {
                let tx = tree.position[0] as f64;
                let tz = tree.position[2] as f64;
                let scale = tree.scale as f64;
                let r = radius * scale.clamp(0.5, 2.0);
                let r2 = r * r;
                let c0 = ((tx - r - origin_x) / spacing).floor() as isize;
                let c1 = ((tx + r - origin_x) / spacing).ceil() as isize;
                let r0 = ((tz - r - origin_z) / spacing).floor() as isize;
                let r1 = ((tz + r - origin_z) / spacing).ceil() as isize;
                let c0 = c0.clamp(0, side as isize - 1) as usize;
                let c1 = c1.clamp(0, side as isize - 1) as usize;
                let r0 = r0.clamp(0, side as isize - 1) as usize;
                let r1 = r1.clamp(0, side as isize - 1) as usize;
                for row in r0..=r1 {
                    for col in c0..=c1 {
                        let index = row * side + col;
                        let vx = origin_x + col as f64 * spacing;
                        let vz = origin_z + row as f64 * spacing;
                        let dx = vx - tx;
                        let dz = vz - tz;
                        let d2 = dx * dx + dz * dz;
                        if d2 <= r2 {
                            let d = d2.sqrt();
                            let influence = 1.0 - d / r;
                            let influence = (influence * influence) as f32; // smooth fade
                            let contribution = influence * darkness * scale as f32 * 0.5;
                            tree_shadow[index] =
                                (tree_shadow[index] + contribution).clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }
        timings.tree_shadow_micros = ts_started.elapsed().as_micros();

        let mut heights = Vec::with_capacity(side * side);
        let mut normals = Vec::with_capacity(side * side);
        let mut surface_data = Vec::with_capacity(side * side);
        let mut surface_aux = Vec::with_capacity(side * side);
        let mut appearance = Vec::with_capacity(side * side);
        let mut min_height = f32::INFINITY;
        let mut max_height = f32::NEG_INFINITY;

        let mut normals_total = 0u128;
        let mut curvature_total = 0u128;
        let mut surface_total = 0u128;

        for row in 0..side {
            let world_z = origin_z + row as f64 * spacing;
            for column in 0..side {
                let world_x = origin_x + column as f64 * spacing;
                let index = (row + 2) * padded_side + column + 2;
                let height = padded_heights[index];

                let n_started = Instant::now();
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
                normals_total += n_started.elapsed().as_micros();

                let c_started = Instant::now();
                let curvature =
                    edge_curvature_from_grid(&padded_heights, padded_side, index, spacing);
                curvature_total += c_started.elapsed().as_micros();

                min_height = min_height.min(height);
                max_height = max_height.max(height);
                heights.push(height);
                normals.push(normal);

                let terrain_shadow = sample_shadow_grid(
                    &shadow_samples,
                    shadow_side,
                    (column as f64 + shadows::SHADOW_MARGIN as f64) / shadows::SHADOW_STRIDE as f64,
                    (row as f64 + shadows::SHADOW_MARGIN as f64) / shadows::SHADOW_STRIDE as f64,
                );
                let vertex_index = row * side + column;
                let shadow = (terrain_shadow + tree_shadow[vertex_index]).clamp(0.0, 1.0);
                let weight_start = (row * side + column) * biome_count;
                let weights = &vertex_weights[weight_start..weight_start + biome_count];
                let s_started = Instant::now();
                let mut material = sampler.surface_data(world_x, world_z, &settings, weights);
                material[3] = curvature;
                let app = sampler.appearance(
                    &settings, weights, material, normal, shadow, height, curvature,
                );
                surface_total += s_started.elapsed().as_micros();
                surface_data.push(material);
                surface_aux.push([shadow, curvature]);
                appearance.push(app);
            }
        }
        timings.normals_micros = normals_total;
        timings.curvature_micros = curvature_total;
        timings.surface_appearance_micros = surface_total;

        // Total generation time before mesh packing.
        timings.total_generation_micros = started.elapsed().as_micros();

        let min_x = origin_x;
        let max_x = origin_x + config.size;
        let min_z = origin_z;
        let max_z = origin_z + config.size;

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
            generation_micros: timings.total_generation_micros,
            tree_forest_density_micros,
            tree_patch_noise_micros,
            tree_biome_field_micros,
            tree_placement_prob_micros,
            tree_terrain_height_micros,
            tree_variant_scale_micros,
            tree_loop_total_micros,
            tree_hashing_early_reject_micros,
            tree_unaccounted_micros,
            tree_candidates,
            tree_accepted,
            tree_underwater_rejected,
            trees: shadow_trees
                .iter()
                .copied()
                .filter(|t| {
                    t.position[0] >= min_x as f32
                        && t.position[0] <= max_x as f32
                        && t.position[2] >= min_z as f32
                        && t.position[2] <= max_z as f32
                })
                .collect(),
            stage_timings: timings,
        }
    } else {
        // Non-profiling path: identical behavior, no timing overhead.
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

        let min_x = origin_x;
        let max_x = origin_x + config.size;
        let min_z = origin_z;
        let max_z = origin_z + config.size;
        let radius = settings.forest.shadow_radius;
        let mut tree_prof = None;
        let shadow_trees = generate_trees(
            seed,
            min_x - radius,
            max_x + radius,
            min_z - radius,
            max_z + radius,
            &settings,
            &mut sampler,
            &mut tree_prof,
        );
        let tree_prof = TreeTimings::default();
        let tree_forest_density_micros = tree_prof.forest_density_micros.as_micros();
        let tree_patch_noise_micros = tree_prof.patch_noise_micros.as_micros();
        let tree_biome_field_micros = tree_prof.biome_field_micros.as_micros();
        let tree_placement_prob_micros = tree_prof.placement_prob_micros.as_micros();
        let tree_terrain_height_micros = tree_prof.terrain_height_micros.as_micros();
        let tree_variant_scale_micros = tree_prof.variant_scale_micros.as_micros();
        let tree_loop_total_micros = tree_prof.loop_total.as_micros();
        let tree_hashing_early_reject_micros = tree_prof.hashing_early_reject.as_micros();
        let tree_unaccounted_micros = tree_prof.unaccounted.as_micros();
        let tree_candidates = tree_prof.candidates;
        let tree_accepted = tree_prof.accepted;
        let tree_underwater_rejected = tree_prof.underwater_rejected;
        let trees: Vec<TreeInstance> = shadow_trees
            .iter()
            .copied()
            .filter(|t| {
                t.position[0] >= min_x as f32
                    && t.position[0] <= max_x as f32
                    && t.position[2] >= min_z as f32
                    && t.position[2] <= max_z as f32
            })
            .collect();

        let mut tree_shadow = vec![0.0_f32; side * side];
        let darkness = settings.forest.shadow_darkness as f32;
        if radius > 0.0 && darkness > 0.0 {
            for tree in &shadow_trees {
                let tx = tree.position[0] as f64;
                let tz = tree.position[2] as f64;
                let scale = tree.scale as f64;
                let r = radius * scale.clamp(0.5, 2.0);
                let r2 = r * r;
                let c0 = ((tx - r - origin_x) / spacing).floor() as isize;
                let c1 = ((tx + r - origin_x) / spacing).ceil() as isize;
                let r0 = ((tz - r - origin_z) / spacing).floor() as isize;
                let r1 = ((tz + r - origin_z) / spacing).ceil() as isize;
                let c0 = c0.clamp(0, side as isize - 1) as usize;
                let c1 = c1.clamp(0, side as isize - 1) as usize;
                let r0 = r0.clamp(0, side as isize - 1) as usize;
                let r1 = r1.clamp(0, side as isize - 1) as usize;
                for row in r0..=r1 {
                    for col in c0..=c1 {
                        let index = row * side + col;
                        let vx = origin_x + col as f64 * spacing;
                        let vz = origin_z + row as f64 * spacing;
                        let dx = vx - tx;
                        let dz = vz - tz;
                        let d2 = dx * dx + dz * dz;
                        if d2 <= r2 {
                            let d = d2.sqrt();
                            let influence = 1.0 - d / r;
                            let influence = (influence * influence) as f32; // smooth fade
                            let contribution = influence * darkness * scale as f32 * 0.5;
                            tree_shadow[index] =
                                (tree_shadow[index] + contribution).clamp(0.0, 1.0);
                        }
                    }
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

        for row in 0..side {
            let world_z = origin_z + row as f64 * spacing;
            for column in 0..side {
                let world_x = origin_x + column as f64 * spacing;
                let index = (row + 2) * padded_side + column + 2;
                let height = padded_heights[index];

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
                let curvature =
                    edge_curvature_from_grid(&padded_heights, padded_side, index, spacing);

                min_height = min_height.min(height);
                max_height = max_height.max(height);
                heights.push(height);
                normals.push(normal);

                let terrain_shadow = sample_shadow_grid(
                    &shadow_samples,
                    shadow_side,
                    (column as f64 + shadows::SHADOW_MARGIN as f64) / shadows::SHADOW_STRIDE as f64,
                    (row as f64 + shadows::SHADOW_MARGIN as f64) / shadows::SHADOW_STRIDE as f64,
                );
                let vertex_index = row * side + column;
                let shadow = (terrain_shadow + tree_shadow[vertex_index]).clamp(0.0, 1.0);
                let weight_start = (row * side + column) * biome_count;
                let weights = &vertex_weights[weight_start..weight_start + biome_count];
                let mut material = sampler.surface_data(world_x, world_z, &settings, weights);
                material[3] = curvature;
                let app = sampler.appearance(
                    &settings, weights, material, normal, shadow, height, curvature,
                );
                surface_data.push(material);
                surface_aux.push([shadow, curvature]);
                appearance.push(app);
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
            tree_forest_density_micros,
            tree_patch_noise_micros,
            tree_biome_field_micros,
            tree_placement_prob_micros,
            tree_terrain_height_micros,
            tree_variant_scale_micros,
            tree_loop_total_micros,
            tree_hashing_early_reject_micros,
            tree_unaccounted_micros,
            tree_candidates,
            tree_accepted,
            tree_underwater_rejected,
            trees,
            stage_timings: StageTimings::default(),
        }
    }
}

#[cfg(test)]
mod tests;
