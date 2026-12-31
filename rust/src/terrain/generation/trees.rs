use crate::terrain::biomes::biome_settings::{ForestSettings, TerrainSettings};
use crate::terrain::generation::sampler::WorldSampler;
use crate::terrain::generator::TreeInstance;
use crate::terrain::noise::ValueNoise2;

fn hash_f64(seed: u32, a: i32, b: i32) -> f64 {
    let mut value = (seed as i32)
        .wrapping_mul(374_761_393)
        .wrapping_add(a.wrapping_mul(668_265_263))
        .wrapping_add(b.wrapping_mul(1_000_000_003)) as u32;
    value = (value ^ (value >> 13)).wrapping_mul(1_274_126_177);
    ((value ^ (value >> 16)) as f64) / 4_294_967_296.0
}

/// Counters for tree placement profiling. Every candidate lands in exactly
/// one `rejected_*` counter or `accepted`. No per-candidate Instant::now()
/// calls are made; all timing is measured once around the whole call site.
#[derive(Default, Clone, Copy, Debug)]
pub struct TreeTimings {
    pub candidates: u64,
    pub rejected_density_bound: u64,
    pub rejected_patch_bound: u64,
    pub rejected_full_density: u64,
    pub rejected_probability: u64,
    pub rejected_underwater: u64,
    pub rejected_slope: u64,
    pub accepted: u64,
    pub patch_noise_evals: u64,
    pub clearing_noise_evals: u64,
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
pub(crate) fn generate_trees(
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
            let roll = hash_f64(
                seed,
                (world_x as i32).wrapping_mul(1000),
                (world_z as i32).wrapping_mul(1000),
            );

            // Step 2a: early reject using only forest density multiplier
            // (no noise). placement_chance <= fd * max_d <= density_mult * max_d.
            if roll > density_mult * max_d {
                if let Some(t) = prof.as_mut() {
                    t.rejected_density_bound += 1;
                }
                continue;
            }

            // Step 2b: compute patch noise once, tighten the bound.
            let patch_sp = patch_smoothstep_value(world_x, world_z, fs, &patch_noise);
            if let Some(t) = prof.as_mut() {
                t.patch_noise_evals += 1;
            }
            let patch_bound = patch_sp * density_mult * max_d;
            if roll > patch_bound {
                if let Some(t) = prof.as_mut() {
                    t.rejected_patch_bound += 1;
                }
                continue;
            }

            // Step 2c: compute clearing noise and full density, then reject.
            // Pass the pre-computed patch_sp to avoid recomputing patch noise.
            let fd = forest_density(world_x, world_z, fs, patch_sp, &clearing_noise);
            if let Some(t) = prof.as_mut() {
                t.clearing_noise_evals += 1;
            }
            if fd <= 0.0 {
                if let Some(t) = prof.as_mut() {
                    t.rejected_full_density += 1;
                }
                continue;
            }
            // Tightest bound: roll > fd * max_d.
            if roll > fd * max_d {
                if let Some(t) = prof.as_mut() {
                    t.rejected_full_density += 1;
                }
                continue;
            }

            // Biome field sampling and weight calculation.
            let fields = sampler.fields(world_x, world_z, settings);
            sampler.prepare_weights(settings, fields);

            // Placement probability calculation.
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
            if placement_chance <= 0.0 || roll > placement_chance {
                if let Some(t) = prof.as_mut() {
                    t.rejected_probability += 1;
                }
                continue;
            }

            // Terrain height and slope sampling.
            let height = sampler.height(world_x, world_z, settings) as f32;
            if height < water_level as f32 {
                if let Some(t) = prof.as_mut() {
                    t.rejected_underwater += 1;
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
            if slope_up < 0.7 {
                if let Some(t) = prof.as_mut() {
                    t.rejected_slope += 1;
                }
                continue;
            }

            // Variant and scale selection.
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
                t.accepted += 1;
            }
            let canopy_width = match tree_type {
                0 => scale * 3.0, // broad canopy (oak-like)
                1 => scale * 2.0, // narrow canopy (pine-like)
                _ => scale * 3.5, // very broad canopy
            };
            trees.push(TreeInstance {
                position: [world_x as f32, height, world_z as f32],
                tree_type,
                scale,
                canopy_width,
            });
        }
    }

    trees
}

#[cfg(test)]
mod tests {
    use super::{TreeTimings, forest_density, generate_trees, patch_smoothstep_value, smoothstep};
    use crate::terrain::biomes::biome_settings::TerrainSettings;
    use crate::terrain::generation::sampler::WorldSampler;
    use crate::terrain::noise::ValueNoise2;
    use std::time::Instant;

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
            assert_eq!(ta.rejected_density_bound, tb.rejected_density_bound);
            assert_eq!(ta.rejected_patch_bound, tb.rejected_patch_bound);
            assert_eq!(ta.rejected_full_density, tb.rejected_full_density);
            assert_eq!(ta.rejected_probability, tb.rejected_probability);
            assert_eq!(ta.rejected_underwater, tb.rejected_underwater);
            assert_eq!(ta.rejected_slope, tb.rejected_slope);
            assert_eq!(ta.patch_noise_evals, tb.patch_noise_evals);
            assert_eq!(ta.clearing_noise_evals, tb.clearing_noise_evals);
        }
    }

    /// Asserts every candidate lands in exactly one rejected_* counter or
    /// accepted: candidates == sum(all rejected) + accepted.
    #[test]
    fn tree_counters_sum_to_candidates() {
        for &seed in &[0u32, 1, 42, 999, 12345] {
            let settings = TerrainSettings::default();
            let mut sampler = WorldSampler::new(seed, &settings);
            let mut prof = Some(TreeTimings::default());
            let _trees = generate_trees(
                seed,
                -64.0,
                64.0,
                -64.0,
                64.0,
                &settings,
                &mut sampler,
                &mut prof,
            );
            let p = prof.unwrap();
            let rejected_sum = p.rejected_density_bound
                + p.rejected_patch_bound
                + p.rejected_full_density
                + p.rejected_probability
                + p.rejected_underwater
                + p.rejected_slope;
            assert_eq!(
                p.candidates,
                rejected_sum + p.accepted,
                "counters do not sum to candidates for seed={seed}"
            );
        }
    }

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
    /// so biome field sampling should never be reached and no trees accepted.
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
        // Biome field sampling (clearing noise) should never be reached.
        assert_eq!(
            p.rejected_density_bound, p.candidates,
            "all candidates should be rejected at density bound with tree_density=0.0"
        );
        assert_eq!(
            p.clearing_noise_evals, 0,
            "no clearing noise evaluations should happen with tree_density=0.0"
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
    /// Loads preset .tres values, compares profiling None vs Some,
    /// runs at least 20 repeats alternating order, black_boxes results.
    /// Ignored by default; run with `cargo test -- --ignored benchmark_tree_placement`.
    #[test]
    #[ignore]
    fn benchmark_tree_placement() {
        use std::hint::black_box;

        // Preset values from godot/resources/preset/terrain/*.tres:
        //   gilo_tree_settings.tres:
        //     forest_patch_size = 206.0
        //     forest_edge_softness = 0.1
        //     forest_min_spacing = 1.5
        //     forest_size_variation = 0.18
        //     tree_shadow_radius = 7.0
        //   gilo_flat_meadow_biome.tres:
        //     tree_density = 1.0 (default biome)
        //   gilo_rolling_hills_biome.tres:
        //     tree_density = 0.0 (non-default biome)
        let settings_preset = {
            let mut s = TerrainSettings::default();
            s.forest.patch_size = 206.0;
            s.forest.edge_softness = 0.1;
            s.forest.min_spacing = 1.5;
            s.forest.density = 1.0;
            s.forest.shadow_radius = 7.0;
            s.forest.trees_enabled = true;
            s.biomes[0].tree_density = 1.0;
            s
        };

        let seeds: [u32; 3] = [0, 42, 999];
        let chunks: [(i32, i32); 4] = [(-5, -3), (-5, 7), (5, -3), (5, 7)];
        let size = 64.0;
        let repeats: usize = 20;

        println!("=== TREE GENERATION BENCHMARK (RELEASE, preset values) ===");
        println!(
            "Preset: patch_size=206, edge_softness=0.1, min_spacing=1.5, density=1.0, shadow_radius=7"
        );
        println!("Preset biome: tree_density=1.0 (flat meadow)");
        println!("Seeds: {:?}", seeds);
        println!("Chunks: {:?}", chunks);
        println!("Size: {}", size);
        println!("Repeats: {} (alternating profiling None/Some)", repeats);
        println!();

        let mut any_profiled: Option<TreeTimings> = None;

        let batch_started = Instant::now();
        let mut total_profiled_us = 0u128;
        let mut total_nonprofiled_us = 0u128;
        let mut profile_runs = 0u64;
        let mut nonprofile_runs = 0u64;

        for repeat in 0..repeats {
            for &seed in &seeds {
                for &(cx, cz) in &chunks {
                    let min_x = cx as f64 * size;
                    let min_z = cz as f64 * size;

                    if repeat % 2 == 0 {
                        // Profile on
                        let settings = settings_preset.clone();
                        let mut sampler = WorldSampler::new(seed, &settings);
                        let mut prof = Some(TreeTimings::default());
                        let started = Instant::now();
                        let trees = generate_trees(
                            seed,
                            min_x,
                            min_x + size,
                            min_z,
                            min_z + size,
                            &settings,
                            &mut sampler,
                            &mut prof,
                        );
                        let elapsed = started.elapsed().as_micros();
                        total_profiled_us += elapsed;
                        profile_runs += 1;
                        any_profiled = Some(prof.unwrap());
                        black_box(trees);
                    } else {
                        // Profile off
                        let settings = settings_preset.clone();
                        let mut sampler = WorldSampler::new(seed, &settings);
                        let started = Instant::now();
                        let trees = generate_trees(
                            seed,
                            min_x,
                            min_x + size,
                            min_z,
                            min_z + size,
                            &settings,
                            &mut sampler,
                            &mut None,
                        );
                        let elapsed = started.elapsed().as_micros();
                        total_nonprofiled_us += elapsed;
                        nonprofile_runs += 1;
                        black_box(trees);
                    }
                }
            }
        }
        let batch_elapsed = batch_started.elapsed();

        let n_prof = profile_runs as f64;
        let n_nonprof = nonprofile_runs as f64;
        println!(
            "Profiled:     avg={:.3} ms/chunk  total={} us  runs={}",
            total_profiled_us as f64 / n_prof / 1000.0,
            total_profiled_us,
            profile_runs
        );
        println!(
            "Non-profiled: avg={:.3} ms/chunk  total={} us  runs={}",
            total_nonprofiled_us as f64 / n_nonprof / 1000.0,
            total_nonprofiled_us,
            nonprofile_runs
        );
        println!(
            "Batch wall time: {} ms for {} chunk-runs",
            batch_elapsed.as_millis(),
            profile_runs + nonprofile_runs
        );

        if let Some(p) = any_profiled {
            let rejected_sum = p.rejected_density_bound
                + p.rejected_patch_bound
                + p.rejected_full_density
                + p.rejected_probability
                + p.rejected_underwater
                + p.rejected_slope;
            println!("");
            println!("Counters (last profiled run):");
            println!("  candidates:           {}", p.candidates);
            println!("  rejected_density:     {}", p.rejected_density_bound);
            println!("  rejected_patch:       {}", p.rejected_patch_bound);
            println!("  rejected_full_density: {}", p.rejected_full_density);
            println!("  rejected_probability: {}", p.rejected_probability);
            println!("  rejected_underwater:  {}", p.rejected_underwater);
            println!("  rejected_slope:       {}", p.rejected_slope);
            println!("  accepted:             {}", p.accepted);
            println!("  patch_noise_evals:    {}", p.patch_noise_evals);
            println!("  clearing_noise_evals: {}", p.clearing_noise_evals);
            println!(
                "  counter sum check:    {} == {} + {} => {}",
                p.candidates,
                rejected_sum,
                p.accepted,
                if p.candidates == rejected_sum + p.accepted {
                    "PASS"
                } else {
                    "FAIL"
                }
            );
        }
    }
}
#[cfg(test)]
mod order_tests {
    #[allow(unused_imports)]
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
                let canopy_width = match tree_type {
                    0 => scale * 3.0,
                    1 => scale * 2.0,
                    _ => scale * 3.5,
                };
                trees.push(crate::terrain::generator::TreeInstance {
                    position: [world_x as f32, height, world_z as f32],
                    tree_type,
                    scale,
                    canopy_width,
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
            let canopy_width = match tree_type {
                0 => scale * 3.0,
                1 => scale * 2.0,
                _ => scale * 3.5,
            };
            trees.push(TreeInstance {
                position: [world_x as f32, height, world_z as f32],
                tree_type,
                scale,
                canopy_width,
            });
        }
    }
    trees
}
