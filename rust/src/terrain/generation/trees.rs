use crate::terrain::biomes::biome_settings::{ForestSettings, TerrainSettings};
use crate::terrain::generation::sampler::WorldSampler;
use crate::terrain::generator::TreeInstance;
use crate::terrain::noise::ValueNoise2;
use std::time::{Duration, Instant};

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
    pub patch_noise_micros: Duration,
    pub forest_density_micros: Duration,
    pub biome_field_micros: Duration,
    pub placement_prob_micros: Duration,
    pub terrain_height_micros: Duration,
    pub variant_scale_micros: Duration,
    pub loop_total: Duration,
    pub hashing_early_reject: Duration,
    pub unaccounted: Duration,
    pub candidates: u64,
    pub accepted: u64,
    pub underwater_rejected: u64,
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    if edge1 <= edge0 {
        return if x < edge0 { 0.0 } else { 1.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Patch noise smoothstep value at a world position, used for progressive
/// early rejection before clearing noise is computed.
fn patch_smoothstep_value(x: f64, z: f64, fs: &ForestSettings, patch_noise: &ValueNoise2) -> f64 {
    let patch_size = fs.patch_size.max(1.0);
    let patch_value = patch_noise.fbm(x / patch_size, z / patch_size);
    let threshold = 1.0 - fs.coverage.clamp(0.0, 1.0);
    let edge = fs.edge_softness.clamp(0.001, 1.0);
    smoothstep(threshold - edge, threshold + edge, patch_value)
}

/// Forest density at a world position, given a pre-computed patch smoothstep value.
/// Returns 0.0 for empty meadow, higher values for denser forest. Deterministic from forest settings.
fn forest_density(
    x: f64,
    z: f64,
    fs: &ForestSettings,
    patch_sp: f64,
    clearing_noise: &ValueNoise2,
) -> f64 {
    let mut d = patch_sp;
    // Clearings: second noise removes chunks inside forests.
    let patch_size = fs.patch_size.max(1.0);
    let clearing_value = clearing_noise.fbm(x / (patch_size * 0.35), z / (patch_size * 0.35));
    let clearing = smoothstep(1.0 - fs.clearing_frequency, 1.0, clearing_value);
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
    let forest_seed = if fs.forest_seed == 0 {
        1
    } else {
        fs.forest_seed
    };
    let patch_noise = ValueNoise2::new(forest_seed);
    let clearing_noise = ValueNoise2::new(forest_seed.wrapping_add(97));

    // Maximum tree density among enabled biomes. Confirmed: biome weights sum
    // to <= 1.0 (normalized_weights_into), so max_d is a valid upper bound on
    // placement chance: placement_chance <= fd * max_d.
    let max_d: f64 = settings
        .biomes
        .iter()
        .filter(|b| b.enabled)
        .map(|b| b.tree_density)
        .fold(0.0_f64, f64::max);
    let density_mult = fs.density.clamp(0.0, 1.0);

    // Reusable buffers to avoid per-candidate allocations.
    let mut variant_weights = vec![0.0_f64; num_variants];

    // World-space grid cells overlapping the requested bounds.
    let start_ix = (min_x / spacing).floor() as i64;
    let end_ix = (max_x / spacing).ceil() as i64;
    let start_iz = (min_z / spacing).floor() as i64;
    let end_iz = (max_z / spacing).ceil() as i64;

    let loop_started = if prof.is_some() {
        Some(Instant::now())
    } else {
        None
    };
    let mut hashing_total = Duration::ZERO;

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

            if let Some(t) = prof.as_mut() {
                t.candidates += 1;
            }

            // Step 1: compute roll first, before any noise sampling.
            let h_roll = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            let roll = hash_f64(
                seed,
                (world_x as i32).wrapping_mul(1000),
                (world_z as i32).wrapping_mul(1000),
            );
            if prof.is_some() {
                hashing_total += h_roll.map(|p| p.elapsed()).unwrap_or_default();
            }

            // Step 2a: early reject using only forest density multiplier
            // (no noise). placement_chance <= fd * max_d <= density_mult * max_d.
            if roll > density_mult * max_d {
                continue;
            }

            // Step 2b: compute patch noise once, tighten the bound.
            let h_patch = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            let patch_sp = patch_smoothstep_value(world_x, world_z, fs, &patch_noise);
            if let Some(t) = prof.as_mut() {
                t.patch_noise_micros += h_patch.map(|p| p.elapsed()).unwrap_or_default();
            }
            let patch_bound = patch_sp * density_mult * max_d;
            if roll > patch_bound {
                continue;
            }

            // Step 2c: compute clearing noise and full density, then reject.
            // Pass the pre-computed patch_sp to avoid recomputing patch noise.
            let h_fd = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            let fd = forest_density(world_x, world_z, fs, patch_sp, &clearing_noise);
            if let Some(t) = prof.as_mut() {
                t.forest_density_micros += h_fd.map(|p| p.elapsed()).unwrap_or_default();
            }
            if fd <= 0.0 {
                continue;
            }
            // Tightest bound: roll > fd * max_d.
            if roll > fd * max_d {
                continue;
            }

            // Biome field sampling and weight calculation.
            let _p1 = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            let fields = sampler.fields(world_x, world_z, settings);
            sampler.prepare_weights(settings, fields);
            if let Some(t) = prof.as_mut() {
                t.biome_field_micros += _p1.map(|p| p.elapsed()).unwrap_or_default();
            }

            // Placement probability calculation.
            let _p2 = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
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
            if let Some(t) = prof.as_mut() {
                t.placement_prob_micros += _p2.map(|p| p.elapsed()).unwrap_or_default();
            }
            if placement_chance <= 0.0 || roll > placement_chance {
                continue;
            }

            // Terrain height and slope sampling.
            let _p3 = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
            let height = sampler.height(world_x, world_z, settings) as f32;
            if height < water_level as f32 {
                if let Some(t) = prof.as_mut() {
                    t.underwater_rejected += 1;
                    t.terrain_height_micros += _p3.map(|p| p.elapsed()).unwrap_or_default();
                }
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
                t.terrain_height_micros += _p3.map(|p| p.elapsed()).unwrap_or_default();
            }
            if slope_up < 0.7 {
                continue;
            }

            // Variant and scale selection.
            let _p4 = if prof.is_some() {
                Some(Instant::now())
            } else {
                None
            };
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
                t.variant_scale_micros += _p4.map(|p| p.elapsed()).unwrap_or_default();
            }

            if let Some(t) = prof.as_mut() {
                t.accepted += 1;
            }
            trees.push(TreeInstance {
                position: [world_x as f32, height, world_z as f32],
                tree_type,
                scale,
            });
        }
    }

    if let Some(t) = prof.as_mut() {
        let loop_total = loop_started.map(|p| p.elapsed()).unwrap_or_default();
        let measured = t.patch_noise_micros
            + t.forest_density_micros
            + t.biome_field_micros
            + t.placement_prob_micros
            + t.terrain_height_micros
            + t.variant_scale_micros
            + hashing_total;
        t.loop_total = loop_total;
        t.hashing_early_reject = hashing_total;
        t.unaccounted = loop_total.saturating_sub(measured);
    }

    trees
}

#[cfg(test)]
mod tests {
    use super::{TreeTimings, forest_density, generate_trees, patch_smoothstep_value, smoothstep};
    use crate::terrain::biomes::biome_settings::TerrainSettings;
    use crate::terrain::generation::sampler::WorldSampler;
    use crate::terrain::noise::ValueNoise2;
    use std::time::Duration;

    fn reference_density(x: f64, z: f64, fs: &TerrainSettings) -> f64 {
        let fs = &fs.forest;
        let patch_size = fs.patch_size.max(1.0);
        let seed = if fs.forest_seed == 0 {
            1
        } else {
            fs.forest_seed
        };
        let patch = ValueNoise2::new(seed).fbm(x / patch_size, z / patch_size);
        let clearing = ValueNoise2::new(seed.wrapping_add(97))
            .fbm(x / (patch_size * 0.35), z / (patch_size * 0.35));
        let threshold = 1.0 - fs.coverage.clamp(0.0, 1.0);
        let edge = fs.edge_softness.clamp(0.001, 1.0);
        let mut d = smoothstep(threshold - edge, threshold + edge, patch);
        let clearing = smoothstep(1.0 - fs.clearing_frequency, 1.0, clearing);
        d *= 1.0 - clearing * fs.clearing_frequency.clamp(0.0, 1.0);
        (d * fs.density.clamp(0.0, 1.0)).clamp(0.0, 1.0)
    }

    #[test]
    fn hoisted_noise_matches_reference_density() {
        let settings = TerrainSettings::default();
        let fs = &settings.forest;
        let seed = if fs.forest_seed == 0 {
            1
        } else {
            fs.forest_seed
        };
        let patch = ValueNoise2::new(seed);
        let clearing = ValueNoise2::new(seed.wrapping_add(97));
        for &(x, z) in &[
            (0.0, 0.0),
            (-123.5, 456.25),
            (4096.0, -4096.0),
            (7.75, -0.125),
        ] {
            let patch_sp = patch_smoothstep_value(x, z, fs, &patch);
            let a = forest_density(x, z, fs, patch_sp, &clearing);
            let b = reference_density(x, z, &settings);
            assert_eq!(a, b, "density mismatch at ({x}, {z})");
        }
    }

    #[test]
    fn generate_trees_is_deterministic_across_calls() {
        for &seed in &[0u32, 1, 42, 999, 12345] {
            let settings = TerrainSettings::default();
            let mut sampler_a = WorldSampler::new(seed, &settings);
            let mut sampler_b = WorldSampler::new(seed, &settings);
            let mut prof_a = Some(TreeTimings::default());
            let mut prof_b = Some(TreeTimings::default());
            let a = generate_trees(
                seed,
                -64.0,
                64.0,
                -64.0,
                64.0,
                &settings,
                &mut sampler_a,
                &mut prof_a,
            );
            let b = generate_trees(
                seed,
                -64.0,
                64.0,
                -64.0,
                64.0,
                &settings,
                &mut sampler_b,
                &mut prof_b,
            );
            assert_eq!(a.len(), b.len(), "count mismatch seed={seed}");
            for (x, y) in a.iter().zip(b.iter()) {
                assert_eq!(x.position, y.position);
                assert_eq!(x.tree_type, y.tree_type);
                assert_eq!(x.scale, y.scale);
            }
            let ta = prof_a.unwrap();
            let tb = prof_b.unwrap();
            assert_eq!(ta.candidates, tb.candidates);
            assert_eq!(ta.accepted, tb.accepted);
        }
    }

    /// Reports the default biome density values and computes the expected
    /// rejection rate from early rejection. With default settings, every
    /// biome has tree_density = 0.0, so max placement chance = 0.0 and all
    /// candidates are rejected at the early-rejection step (roll > 0.0).
    #[test]
    fn default_biome_density_and_rejection_rate() {
        let settings = TerrainSettings::default();
        let fs = &settings.forest;

        // Report per-biome tree density.
        let tree_densities: Vec<f64> = settings.biomes.iter().map(|b| b.tree_density).collect();
        let max_d: f64 = tree_densities.iter().copied().fold(0.0, f64::max);

        eprintln!("Default biome tree densities: {:?}", tree_densities);
        eprintln!(
            "Forest settings: density={}, coverage={}, trees_enabled={}",
            fs.density, fs.coverage, fs.trees_enabled
        );
        eprintln!(
            "Max tree density (upper bound on placement chance / fd): {}",
            max_d
        );

        // With default settings: tree_density = 0.0 for all biomes,
        // so max_d = 0.0 and fd * 0.0 = 0.0.
        // roll is in [0,1), so roll > 0.0 is almost always true.
        // Expected rejection rate at early rejection: ~100%.
        assert_eq!(max_d, 0.0);
        assert!(fs.density > 0.0, "forest density should be positive");
        assert!(fs.trees_enabled, "trees should be enabled by default");
    }

    /// Verifies that early rejection actually skips expensive biome field
    /// sampling. With default settings (tree_density = 0.0), every candidate
    /// should be rejected at the early-rejection step (roll > fd * 0.0 = 0.0),
    /// so biome_field_micros should be 0.
    #[test]
    fn early_rejection_skips_biome_field_sampling() {
        let settings = TerrainSettings::default();
        let mut sampler = WorldSampler::new(42, &settings);
        let mut prof = Some(TreeTimings::default());
        let _trees = generate_trees(
            42,
            -64.0,
            64.0,
            -64.0,
            64.0,
            &settings,
            &mut sampler,
            &mut prof,
        );
        let p = prof.unwrap();

        // With default tree_density = 0.0, max_d = 0.0,
        // so roll > fd * 0.0 = 0.0 for all candidates with roll > 0.
        // Biome field sampling should never be reached.
        assert_eq!(
            p.biome_field_micros,
            Duration::ZERO,
            "biome field sampling should be skipped by early rejection with default tree_density=0.0"
        );
        assert_eq!(
            p.accepted, 0,
            "no trees should be accepted with default tree_density=0.0"
        );
        assert!(p.candidates > 0, "should have evaluated candidates");
    }

    /// Regression test: early rejection must not change tree outputs.
    /// Compares generate_trees (with early rejection) against a reference
    /// implementation that computes roll after biome field sampling
    /// (no early rejection). Outputs must be identical.
    #[test]
    fn early_rejection_matches_reference_without_early_rejection() {
        for &seed in &[0u32, 1, 42, 999, 12345] {
            for density in &[0.0, 0.25, 0.5, 1.0] {
                for neg in &[false, true] {
                    let mut settings = TerrainSettings::default();
                    settings.forest.density = *density;
                    if *density > 0.0 {
                        settings.biomes[0].tree_density = 0.5;
                    }
                    let cx = if *neg { -5 } else { 5 };
                    let cz = if *neg { -3 } else { 7 };
                    let size = 64.0;
                    let min_x = cx as f64 * size;
                    let min_z = cz as f64 * size;
                    let mut a = WorldSampler::new(seed, &settings);
                    let mut b = WorldSampler::new(seed, &settings);
                    let mut prof = Some(TreeTimings::default());
                    let new_trees = generate_trees(
                        seed,
                        min_x,
                        min_x + size,
                        min_z,
                        min_z + size,
                        &settings,
                        &mut a,
                        &mut prof,
                    );
                    let ref_trees = super::generate_trees_reference(
                        seed,
                        min_x,
                        min_x + size,
                        min_z,
                        min_z + size,
                        &settings,
                        &mut b,
                    );
                    assert_eq!(
                        new_trees.len(),
                        ref_trees.len(),
                        "count mismatch seed={seed} density={density} neg={neg}"
                    );
                    for (x, y) in new_trees.iter().zip(ref_trees.iter()) {
                        assert_eq!(
                            x.position, y.position,
                            "pos mismatch seed={seed} density={density} neg={neg}"
                        );
                        assert_eq!(
                            x.tree_type, y.tree_type,
                            "type mismatch seed={seed} density={density} neg={neg}"
                        );
                        assert_eq!(
                            x.scale, y.scale,
                            "scale mismatch seed={seed} density={density} neg={neg}"
                        );
                    }
                }
            }
        }
    }

    /// Benchmark: measure tree placement timing and rejection statistics.
    /// Ignored by default; run with `cargo test -- --ignored benchmark_tree_placement`.
    #[test]
    #[ignore]
    fn benchmark_tree_placement() {
        let seeds: [u32; 5] = [0, 1, 42, 999, 12345];
        let densities: [f64; 2] = [0.0, 1.0];
        let chunks: [(i32, i32); 4] = [(-5, -3), (-5, 7), (5, -3), (5, 7)];
        let size = 64.0;

        println!("=== TREE GENERATION BENCHMARK (RELEASE) ===");
        println!("Seeds: {:?}", seeds);
        println!("Densities: {:?}", densities);
        println!("Chunks: {:?}", chunks);
        println!("Size: {}", size);
        println!();

        for &density in &densities {
            for &(cx, cz) in &chunks {
                let mut total_loop = 0u128;
                let mut max_loop = 0u128;
                let mut total_hashing = 0u128;
                let mut max_hashing = 0u128;
                let mut total_biome_field = 0u128;
                let mut max_biome_field = 0u128;
                let mut total_forest_density = 0u128;
                let mut max_forest_density = 0u128;
                let mut total_unaccounted = 0u128;
                let mut max_unaccounted = 0u128;
                let mut total_candidates = 0u64;
                let mut total_accepted = 0u64;
                let mut total_underwater = 0u64;
                let mut runs = 0u64;

                for &seed in &seeds {
                    let mut settings = TerrainSettings::default();
                    settings.forest.density = density;
                    if density > 0.0 {
                        settings.biomes[0].tree_density = 0.5;
                    }
                    let min_x = cx as f64 * size;
                    let min_z = cz as f64 * size;
                    let mut sampler = WorldSampler::new(seed, &settings);
                    let mut prof = Some(TreeTimings::default());
                    let _trees = generate_trees(
                        seed,
                        min_x,
                        min_x + size,
                        min_z,
                        min_z + size,
                        &settings,
                        &mut sampler,
                        &mut prof,
                    );
                    let p = prof.unwrap();
                    runs += 1;

                    let loop_us = p.loop_total.as_micros();
                    let hashing_us = p.hashing_early_reject.as_micros();
                    let bf_us = p.biome_field_micros.as_micros();
                    let fd_us = p.forest_density_micros.as_micros();
                    let ua_us = p.unaccounted.as_micros();

                    total_loop += loop_us;
                    max_loop = max_loop.max(loop_us);
                    total_hashing += hashing_us;
                    max_hashing = max_hashing.max(hashing_us);
                    total_biome_field += bf_us;
                    max_biome_field = max_biome_field.max(bf_us);
                    total_forest_density += fd_us;
                    max_forest_density = max_forest_density.max(fd_us);
                    total_unaccounted += ua_us;
                    max_unaccounted = max_unaccounted.max(ua_us);
                    total_candidates += p.candidates;
                    total_accepted += p.accepted;
                    total_underwater += p.underwater_rejected;
                }

                let n = runs as f64;
                println!("Density={:.1} Chunk=({},{}):", density, cx, cz);
                println!("  Runs: {}", runs);
                println!(
                    "  Loop total:   avg={:.2}us  max={}us",
                    total_loop as f64 / n,
                    max_loop
                );
                println!(
                    "  Hashing:      avg={:.2}us  max={}us",
                    total_hashing as f64 / n,
                    max_hashing
                );
                println!(
                    "  Forest density: avg={:.2}us  max={}us",
                    total_forest_density as f64 / n,
                    max_forest_density
                );
                println!(
                    "  Biome field:  avg={:.2}us  max={}us",
                    total_biome_field as f64 / n,
                    max_biome_field
                );
                println!(
                    "  Unaccounted:  avg={:.2}us  max={}us",
                    total_unaccounted as f64 / n,
                    max_unaccounted
                );
                println!(
                    "  Candidates:   avg={:.1}  total={}",
                    total_candidates as f64 / n,
                    total_candidates
                );
                println!(
                    "  Accepted:     avg={:.1}  total={}",
                    total_accepted as f64 / n,
                    total_accepted
                );
                println!(
                    "  Underwater:   avg={:.1}  total={}",
                    total_underwater as f64 / n,
                    total_underwater
                );
                let rejection_rate = if total_candidates > 0 {
                    (1.0 - total_accepted as f64 / total_candidates as f64) * 100.0
                } else {
                    0.0
                };
                println!("  Rejection rate: {:.2}%", rejection_rate);
                println!();
            }
        }
    }
}

#[cfg(test)]
mod order_tests {
    use super::generate_trees;
    use crate::terrain::biomes::biome_settings::TerrainSettings;
    use crate::terrain::generation::sampler::WorldSampler;

    fn generate_old_order(
        seed: u32,
        min_x: f64,
        max_x: f64,
        min_z: f64,
        max_z: f64,
        settings: &TerrainSettings,
        sampler: &mut WorldSampler,
    ) -> Vec<crate::terrain::generator::TreeInstance> {
        let fs = &settings.forest;
        let mut trees = Vec::new();
        let spacing = fs.min_spacing.clamp(1.0, 64.0) as f64;
        let water_level = settings.water.water_level;
        let start_ix = (min_x / spacing).floor() as i64;
        let end_ix = (max_x / spacing).ceil() as i64;
        let start_iz = (min_z / spacing).floor() as i64;
        let end_iz = (max_z / spacing).ceil() as i64;
        let forest_seed = if fs.forest_seed == 0 {
            1
        } else {
            fs.forest_seed
        };
        let patch = crate::terrain::noise::ValueNoise2::new(forest_seed);
        let clearing = crate::terrain::noise::ValueNoise2::new(forest_seed.wrapping_add(97));
        for ix in start_ix..=end_ix {
            for iz in start_iz..=end_iz {
                let cell_seed = seed
                    .wrapping_mul(374_761_393)
                    .wrapping_add(ix as u32)
                    .wrapping_mul(668_265_263)
                    .wrapping_add(iz as u32);
                let ox = (super::hash_f64(cell_seed, ix as i32, iz as i32) - 0.5) * spacing * 0.8;
                let oz = (super::hash_f64(cell_seed.wrapping_add(1), ix as i32, iz as i32) - 0.5)
                    * spacing
                    * 0.8;
                let world_x = ix as f64 * spacing + spacing * 0.5 + ox;
                let world_z = iz as f64 * spacing + spacing * 0.5 + oz;
                if world_x < min_x || world_x > max_x || world_z < min_z || world_z > max_z {
                    continue;
                }
                let patch_sp = super::patch_smoothstep_value(world_x, world_z, fs, &patch);
                let fd = super::forest_density(world_x, world_z, fs, patch_sp, &clearing);
                if fd <= 0.0 {
                    continue;
                }
                let fields = sampler.fields(world_x, world_z, settings);
                sampler.prepare_weights(settings, fields);
                let mut chance = 0.0_f64;
                let mut vw = vec![0.0_f64; fs.variants.len().max(1)];
                for (biome, &w) in settings.biomes.iter().zip(sampler.weights.iter()) {
                    if w <= 0.0 || !biome.enabled {
                        continue;
                    }
                    let bw = w * biome.tree_density * fd;
                    chance += bw;
                    for (i, v) in fs.variants.iter().enumerate() {
                        vw[i] += bw * v.spawn_weight.max(0.0);
                    }
                }
                if chance <= 0.0 {
                    continue;
                }
                let roll = super::hash_f64(
                    seed,
                    (world_x as i32).wrapping_mul(1000),
                    (world_z as i32).wrapping_mul(1000),
                );
                if roll > chance {
                    continue;
                }
                let height = sampler.height(world_x, world_z, settings) as f32;
                let eps = 1.0_f64;
                let h_px = sampler.height(world_x + eps, world_z, settings);
                let h_mx = sampler.height(world_x - eps, world_z, settings);
                let h_pz = sampler.height(world_x, world_z + eps, settings);
                let h_mz = sampler.height(world_x, world_z - eps, settings);
                let dx = (h_px - h_mx) / (2.0 * eps);
                let dz = (h_pz - h_mz) / (2.0 * eps);
                let slope_up = 1.0 / (1.0 + dx * dx + dz * dz).sqrt();
                if height < water_level as f32 || slope_up < 0.7 {
                    continue;
                }
                let type_roll = super::hash_f64(
                    seed.wrapping_add(1),
                    (world_x as i32).wrapping_mul(1000),
                    (world_z as i32).wrapping_mul(1000),
                );
                let type_total: f64 = vw.iter().sum();
                let mut tree_type = 0u8;
                if type_total > 0.0 {
                    let r = type_roll * type_total;
                    let mut acc = 0.0;
                    for (i, &w) in vw.iter().enumerate() {
                        acc += w;
                        if r < acc {
                            tree_type = i as u8;
                            break;
                        }
                        tree_type = (fs.variants.len().max(1) - 1) as u8;
                    }
                }
                let scale_roll = super::hash_f64(
                    seed.wrapping_add(2),
                    (world_x as i32).wrapping_mul(1000),
                    (world_z as i32).wrapping_mul(1000),
                );
                let variant = &fs.variants[tree_type as usize % fs.variants.len().max(1)];
                let min_s = variant.min_scale as f32;
                let max_s = variant.max_scale as f32;
                let scale = min_s + (max_s - min_s) * scale_roll as f32;
                trees.push(crate::terrain::generator::TreeInstance {
                    position: [world_x as f32, height, world_z as f32],
                    tree_type,
                    scale,
                });
            }
        }
        trees
    }

    #[test]
    fn new_order_matches_old_order_across_seeds_and_coords() {
        for &seed in &[0u32, 1, 7, 42, 123, 9999] {
            for &(cx, cz) in &[(0i32, 0i32), (-3, 5), (17, -22), (64, 64)] {
                let settings = TerrainSettings::default();
                let size = 64.0;
                let min_x = cx as f64 * size;
                let min_z = cz as f64 * size;
                let mut a = WorldSampler::new(seed, &settings);
                let mut b = WorldSampler::new(seed, &settings);
                let mut prof = Some(super::TreeTimings::default());
                let new_trees = generate_trees(
                    seed,
                    min_x,
                    min_x + size,
                    min_z,
                    min_z + size,
                    &settings,
                    &mut a,
                    &mut prof,
                );
                let old_trees = generate_old_order(
                    seed,
                    min_x,
                    min_x + size,
                    min_z,
                    min_z + size,
                    &settings,
                    &mut b,
                );
                assert_eq!(
                    new_trees.len(),
                    old_trees.len(),
                    "count seed={seed} chunk=({cx},{cz})"
                );
                for (x, y) in new_trees.iter().zip(old_trees.iter()) {
                    assert_eq!(x.position, y.position, "pos seed={seed} chunk=({cx},{cz})");
                    assert_eq!(
                        x.tree_type, y.tree_type,
                        "type seed={seed} chunk=({cx},{cz})"
                    );
                    assert_eq!(x.scale, y.scale, "scale seed={seed} chunk=({cx},{cz})");
                }
            }
        }
    }
}

/// Reference implementation of generate_trees WITHOUT early rejection.
/// Computes roll after biome field sampling (old behavior). Used to verify
/// that early rejection produces identical results.
#[cfg(test)]
fn generate_trees_reference(
    seed: u32,
    min_x: f64,
    max_x: f64,
    min_z: f64,
    max_z: f64,
    settings: &TerrainSettings,
    sampler: &mut WorldSampler,
) -> Vec<TreeInstance> {
    let mut trees = Vec::new();
    let fs = &settings.forest;
    if !fs.trees_enabled {
        return trees;
    }
    let spacing = fs.min_spacing.clamp(1.0, 64.0) as f64;
    let water_level = settings.water.water_level;
    let num_variants = fs.variants.len().max(1);
    let forest_seed = if fs.forest_seed == 0 {
        1
    } else {
        fs.forest_seed
    };
    let patch_noise = ValueNoise2::new(forest_seed);
    let clearing_noise = ValueNoise2::new(forest_seed.wrapping_add(97));
    let mut variant_weights = vec![0.0_f64; num_variants];
    let start_ix = (min_x / spacing).floor() as i64;
    let end_ix = (max_x / spacing).ceil() as i64;
    let start_iz = (min_z / spacing).floor() as i64;
    let end_iz = (max_z / spacing).ceil() as i64;

    for ix in start_ix..=end_ix {
        for iz in start_iz..=end_iz {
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
            if world_x < min_x || world_x > max_x || world_z < min_z || world_z > max_z {
                continue;
            }

            let patch_sp = patch_smoothstep_value(world_x, world_z, fs, &patch_noise);
            let fd = forest_density(world_x, world_z, fs, patch_sp, &clearing_noise);
            if fd <= 0.0 {
                continue;
            }

            // Biome field sampling happens BEFORE roll (no early rejection).
            let fields = sampler.fields(world_x, world_z, settings);
            sampler.prepare_weights(settings, fields);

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

            // Roll computed AFTER biome field sampling.
            let roll = hash_f64(
                seed,
                (world_x as i32).wrapping_mul(1000),
                (world_z as i32).wrapping_mul(1000),
            );
            if placement_chance <= 0.0 || roll > placement_chance {
                continue;
            }

            let height = sampler.height(world_x, world_z, settings) as f32;
            if height < water_level as f32 {
                continue;
            }
            let eps = 1.0_f64;
            let h_px = sampler.height(world_x + eps, world_z, settings);
            let h_mx = sampler.height(world_x - eps, world_z, settings);
            let h_pz = sampler.height(world_x, world_z + eps, settings);
            let h_mz = sampler.height(world_x, world_z - eps, settings);
            let dx = (h_px - h_mx) / (2.0 * eps);
            let dz = (h_pz - h_mz) / (2.0 * eps);
            let slope_up = 1.0 / (1.0 + dx * dx + dz * dz).sqrt();
            if slope_up < 0.7 {
                continue;
            }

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
            let scale_roll = hash_f64(
                seed.wrapping_add(2),
                (world_x as i32).wrapping_mul(1000),
                (world_z as i32).wrapping_mul(1000),
            );
            let variant = &fs.variants[tree_type as usize % num_variants];
            let min_s = variant.min_scale as f32;
            let max_s = variant.max_scale as f32;
            let scale = min_s + (max_s - min_s) * scale_roll as f32;
            trees.push(TreeInstance {
                position: [world_x as f32, height, world_z as f32],
                tree_type,
                scale,
            });
        }
    }
    trees
}
