use crate::terrain::biomes::biome_settings::{ForestSettings, TerrainSettings};
use crate::terrain::generation::sampler::WorldSampler;
use crate::terrain::generator::TreeInstance;
use crate::terrain::noise::ValueNoise2;
use std::time::Instant;

fn hash_f64(seed: u32, a: i32, b: i32) -> f64 {
    let mut value = (seed as i32)
        .wrapping_mul(374_761_393)
        .wrapping_add(a.wrapping_mul(668_265_263))
        .wrapping_add(b.wrapping_mul(1_000_000_003)) as u32;
    value = (value ^ (value >> 13)).wrapping_mul(1_274_126_177);
    ((value ^ (value >> 16)) as f64) / 4_294_967_296.0
}

#[derive(Default)]
pub struct TreeTimings {
    pub placement_micros: u128,
    pub sample_micros: u128,
    pub accept_micros: u128,
    pub variant_micros: u128,
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    if edge1 <= edge0 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Forest density at a world position. Returns 0.0 for empty meadow,
/// higher values for denser forest. Deterministic from forest settings.
fn forest_density(x: f64, z: f64, fs: &ForestSettings) -> f64 {
    let patch_size = fs.patch_size.max(1.0);
    let seed = if fs.forest_seed == 0 {
        1
    } else {
        fs.forest_seed
    };
    let patch_noise = ValueNoise2::new(seed).fbm(x / patch_size, z / patch_size);
    // patch_noise in [0,1]; coverage controls threshold.
    let threshold = 1.0 - fs.coverage.clamp(0.0, 1.0);
    let edge = fs.edge_softness.clamp(0.001, 1.0);
    let mut d = smoothstep(threshold - edge, threshold + edge, patch_noise);
    // Clearings: second noise removes chunks inside forests.
    let clearing_noise = ValueNoise2::new(seed.wrapping_add(97))
        .fbm(x / (patch_size * 0.35), z / (patch_size * 0.35));
    let clearing = smoothstep(1.0 - fs.clearing_frequency, 1.0, clearing_noise);
    d *= 1.0 - clearing * fs.clearing_frequency.clamp(0.0, 1.0);
    // Apply overall forest density multiplier.
    (d * fs.density.clamp(0.0, 1.0)).clamp(0.0, 1.0)
}

/// Deterministic tree placement within an explicit world-space bounding box.
///
/// Tree positions, sizes and variants are derived only from the world position
/// and seed, so calling this with overlapping/expanded bounds yields identical
/// results for the shared region. This lets callers sample trees from a region
/// slightly larger than a chunk (to catch shadows crossing chunk boundaries)
/// while rendering only the trees that fall inside the chunk.
pub(super) fn generate_trees(
    seed: u32,
    min_x: f64,
    max_x: f64,
    min_z: f64,
    max_z: f64,
    settings: &TerrainSettings,
    sampler: &mut WorldSampler,
    prof: &mut Option<TreeTimings>,
) -> Vec<TreeInstance> {
    let mut trees = Vec::new();
    let fs = &settings.forest;
    if !fs.trees_enabled {
        return trees;
    }
    let spacing = fs.min_spacing.clamp(1.0, 64.0) as f64;
    let water_level = settings.water.water_level;
    let num_variants = fs.variants.len().max(1);

    // Reusable buffers to avoid per-candidate allocations.
    let mut variant_weights = vec![0.0_f64; num_variants];

    // World-space grid cells overlapping the requested bounds.
    let start_ix = (min_x / spacing).floor() as i64;
    let end_ix = (max_x / spacing).ceil() as i64;
    let start_iz = (min_z / spacing).floor() as i64;
    let end_iz = (max_z / spacing).ceil() as i64;

    for ix in start_ix..=end_ix {
        for iz in start_iz..=end_iz {
            // Deterministic random offset within the cell.
            let cell_seed = seed
                .wrapping_mul(374_761_393)
                .wrapping_add(ix as u32)
                .wrapping_mul(668_265_263)
                .wrapping_add(iz as u32);
            let ox = (hash_f64(cell_seed, ix as i32, iz as i32) - 0.5) * spacing * 0.8;
            let oz =
                (hash_f64(cell_seed.wrapping_add(1), ix as i32, iz as i32) - 0.5) * spacing * 0.8;
            let world_x = ix as f64 * spacing + spacing * 0.5 + ox;
            let world_z = iz as f64 * spacing + spacing * 0.5 + oz;

            // Keep within chunk bounds (small margin).
            if world_x < min_x || world_x > max_x || world_z < min_z || world_z > max_z {
                continue;
            }

            let _p0 = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            // Forest density at this point.
            let fd = forest_density(world_x, world_z, fs);
            if fd <= 0.0 {
                continue;
            }

            // Biome weights at this point.
            let fields = sampler.fields(world_x, world_z, settings);
            sampler.prepare_weights(settings, fields);
            if let Some(t) = prof.as_mut() {
                t.placement_micros += _p0.map(|p| p.elapsed().as_micros()).unwrap_or(0);
            }

            // Placement chance from biome weights x tree_density x forest density.
            let mut placement_chance = 0.0_f64;
            for w in variant_weights.iter_mut() {
                *w = 0.0;
            }
            for (biome, &w) in settings.biomes.iter().zip(sampler.weights.iter()) {
                if w <= 0.0 || !biome.enabled {
                    continue;
                }
                let bw = w * biome.tree_density * fd;
                placement_chance += bw;
                for (i, v) in fs.variants.iter().enumerate() {
                    variant_weights[i] += bw * v.spawn_weight.max(0.0);
                }
            }
            if placement_chance <= 0.0 {
                continue;
            }

            // Deterministic placement decision.
            let roll = hash_f64(
                seed,
                (world_x as i32).wrapping_mul(1000),
                (world_z as i32).wrapping_mul(1000),
            );
            if roll > placement_chance {
                continue;
            }

            let _p1 = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            // Terrain height + slope.
            let height = sampler.height(world_x, world_z, settings) as f32;
            if height < water_level as f32 {
                continue;
            }
            // Slope check via finite differences.
            let eps = 1.0_f64;
            let h_px = sampler.height(world_x + eps, world_z, settings);
            let h_mx = sampler.height(world_x - eps, world_z, settings);
            let h_pz = sampler.height(world_x, world_z + eps, settings);
            let h_mz = sampler.height(world_x, world_z - eps, settings);
            let dx = (h_px - h_mx) / (2.0 * eps);
            let dz = (h_pz - h_mz) / (2.0 * eps);
            let slope_up = 1.0 / (1.0 + dx * dx + dz * dz).sqrt();
            if let Some(t) = prof.as_mut() {
                t.sample_micros += _p1.map(|p| p.elapsed().as_micros()).unwrap_or(0);
            }
            if slope_up < 0.7 {
                continue;
            }

            let _p2 = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            // Type selection among variants by spawn weight.
            let type_roll = hash_f64(
                seed.wrapping_add(1),
                (world_x as i32).wrapping_mul(1000),
                (world_z as i32).wrapping_mul(1000),
            );
            let type_total: f64 = variant_weights.iter().sum();
            let mut tree_type: u8 = 0;
            if type_total > 0.0 {
                let r = type_roll * type_total;
                let mut acc = 0.0;
                for (i, &w) in variant_weights.iter().enumerate() {
                    acc += w;
                    if r < acc {
                        tree_type = i as u8;
                        break;
                    }
                    tree_type = (num_variants - 1) as u8;
                }
            }

            // Scale variation from chosen variant range.
            let scale_roll = hash_f64(
                seed.wrapping_add(2),
                (world_x as i32).wrapping_mul(1000),
                (world_z as i32).wrapping_mul(1000),
            );
            let variant = &fs.variants[tree_type as usize % num_variants];
            let min_s = variant.min_scale as f32;
            let max_s = variant.max_scale as f32;
            let scale = min_s + (max_s - min_s) * scale_roll as f32;
            if let Some(t) = prof.as_mut() {
                t.accept_micros += _p2.map(|p| p.elapsed().as_micros()).unwrap_or(0);
                t.variant_micros += Instant::now().elapsed().as_micros();
            }

            trees.push(TreeInstance {
                position: [world_x as f32, height, world_z as f32],
                tree_type,
                scale,
            });
        }
    }

    trees
}
