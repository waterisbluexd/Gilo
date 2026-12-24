use crate::terrain::biomes::biome_settings::TerrainSettings;
use crate::terrain::generator::TreeInstance;

fn hash_f64(seed: u32, a: i32, b: i32) -> f64 {
    let mut value = (seed as i32)
        .wrapping_mul(374_761_393)
        .wrapping_add(a.wrapping_mul(668_265_263))
        .wrapping_add(b.wrapping_mul(1_000_000_003)) as u32;
    value = (value ^ (value >> 13)).wrapping_mul(1_274_126_177);
    ((value ^ (value >> 16)) as f64) / 4_294_967_296.0
}

/// Deterministic tree placement for a terrain chunk.
///
/// Candidates are sampled on a subsampled vertex grid. Placement probability
/// is driven by each biome's weight at that point multiplied by its
/// `tree_density`. Trees are kept off water and off steep slopes.
pub(super) fn generate_trees(
    seed: u32,
    chunk_x: i32,
    chunk_z: i32,
    settings: &TerrainSettings,
    heights: &[f32],
    normals: &[[f32; 3]],
    biome_weights: &[f64],
    biome_count: usize,
    size: f32,
    resolution: usize,
) -> Vec<TreeInstance> {
    let mut trees = Vec::new();
    let side = resolution + 1;
    let spacing = size / resolution as f32;
    let half_size = size * 0.5;
    let water_level = settings.water.water_level as f32;

    // Subsample the vertex grid so we don't place a candidate at every vertex.
    let stride: usize = 4;

    for row in (0..side).step_by(stride) {
        for column in (0..side).step_by(stride) {
            let index = row * side + column;
            let height = heights[index];
            let normal = normals[index];
            let weight_start = index * biome_count;
            let weights = &biome_weights[weight_start..weight_start + biome_count];

            // Avoid water.
            if height < water_level {
                continue;
            }
            // Avoid steep slopes (normal[1] is the up component).
            if normal[1] < 0.7 {
                continue;
            }

            // Placement chance from biome weights × tree_density.
            let mut placement_chance = 0.0_f64;
            let mut oak_weight = 0.0_f64;
            let mut pine_weight = 0.0_f64;
            let mut third_weight = 0.0_f64;
            for (biome, &weight) in settings.biomes.iter().zip(weights.iter()) {
                if weight <= 0.0 {
                    continue;
                }
                let w = weight as f64 * biome.tree_density;
                placement_chance += w;
                let rest = 1.0 - biome.tree_oak_ratio;
                oak_weight += w * biome.tree_oak_ratio;
                pine_weight += w * rest * 0.6;
                third_weight += w * rest * 0.4;
            }
            if placement_chance <= 0.0 {
                continue;
            }

            // Deterministic placement decision.
            let world_x = chunk_x as f32 * size + column as f32 * spacing - half_size;
            let world_z = chunk_z as f32 * size + row as f32 * spacing - half_size;
            let roll = hash_f64(
                seed,
                chunk_x * 1000 + column as i32,
                chunk_z * 1000 + row as i32,
            );
            if roll as f32 > placement_chance as f32 {
                continue;
            }

            // Tree type: weighted choice among oak (0), pine (1) and third (2).
            let type_roll = hash_f64(
                seed,
                chunk_x * 1000 + column as i32 + 1,
                chunk_z * 1000 + row as i32 + 1,
            );
            let type_total = oak_weight + pine_weight + third_weight;
            let tree_type = if type_total > 0.0 {
                let cumulative = oak_weight;
                let r = type_roll as f64 * type_total;
                if r < cumulative {
                    0
                } else if r < cumulative + pine_weight {
                    1
                } else {
                    2
                }
            } else {
                0
            };

            // Scale variation.
            let scale_roll = hash_f64(
                seed,
                chunk_x * 1000 + column as i32 + 2,
                chunk_z * 1000 + row as i32 + 2,
            );
            let scale = 0.8 + scale_roll as f32 * 0.4;

            trees.push(TreeInstance {
                position: [world_x, height, world_z],
                tree_type,
                scale,
            });
        }
    }

    trees
}
