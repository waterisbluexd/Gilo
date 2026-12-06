use super::{TerrainSettings, sampler::WorldSampler};

pub(super) fn sample_height_grid(
    sampler: &mut WorldSampler,
    settings: &TerrainSettings,
    origin_x: f64,
    origin_z: f64,
    spacing: f64,
    resolution: usize,
    padded_side: usize,
    biome_count: usize,
) -> (Vec<f32>, Vec<f64>) {
    let side = resolution + 1;
    let mut padded_heights = vec![0.0_f32; padded_side * padded_side];
    let mut vertex_weights = vec![0.0_f64; side * side * biome_count];

    for row in 0..padded_side {
        let world_z = origin_z + (row as f64 - 2.0) * spacing;
        for column in 0..padded_side {
            let world_x = origin_x + (column as f64 - 2.0) * spacing;
            padded_heights[row * padded_side + column] =
                sampler.height(world_x, world_z, settings) as f32;
            if (2..side + 2).contains(&row) && (2..side + 2).contains(&column) {
                let vertex_index = (row - 2) * side + column - 2;
                let weight_start = vertex_index * biome_count;
                vertex_weights[weight_start..weight_start + biome_count]
                    .copy_from_slice(&sampler.weights);
            }
        }
    }

    (padded_heights, vertex_weights)
}
