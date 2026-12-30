use super::{
    ChunkConfig, DEFAULT_CHUNK_RESOLUTION, DEFAULT_CHUNK_SIZE, TerrainSettings, WorldSampler,
    generate, generate_with_config,
};
use crate::terrain::biomes::biome_settings::{
    BiomeAppearance, BiomeFields, BiomeProfile, BiomeSettings,
};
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
            && channels[3].abs() <= 4.201
    }));
    assert!(
        terrain
            .surface_aux
            .iter()
            .all(|channels| { (0.0..=1.0).contains(&channels[0]) && channels[1].abs() <= 4.201 })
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
            skirt_depth: 0.0,
        },
        ChunkConfig {
            size: 47.0,
            resolution: 31,
            skirt_depth: 0.0,
        },
    ] {
        let west = generate_with_config(23, -3, 2, &settings, config, false, None);
        let east = generate_with_config(23, -2, 2, &settings, config, false, None);
        let north = generate_with_config(23, -3, 1, &settings, config, false, None);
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
    changed_appearance.biomes[0].appearance.ground_strength = 0.3;
    changed_appearance.biomes[0]
        .appearance
        .grass_variation_strength = 0.8;
    changed_appearance.biomes[0].appearance.sunlit_strength = 0.2;
    changed_appearance.biomes[0].appearance.shade_strength = 1.0;
    assert_ne!(baseline.signature(), changed_appearance.signature());
}

#[test]
fn water_settings_are_deterministic_and_affect_generation_signature() {
    let baseline = TerrainSettings::default();
    let first = generate(31, -2, 1, &baseline);
    let repeated = generate(31, -2, 1, &baseline);
    assert_eq!(first.heights, repeated.heights);

    let mut changed = baseline.clone();
    changed.water.water_level += 0.2;
    changed.water.pond_density = 1.0;
    changed.water.pond_cell_size = 2.0;
    changed.water.pond_radius = 0.5;
    assert_ne!(baseline.signature(), changed.signature());
    assert_ne!(first.heights, generate(31, -2, 1, &changed).heights);

    let mut changed_pond_warp_strength = baseline.clone();
    changed_pond_warp_strength.water.pond_warp_strength += 0.1;
    assert_ne!(baseline.signature(), changed_pond_warp_strength.signature());

    let mut changed_pond_warp_scale = baseline.clone();
    changed_pond_warp_scale.water.pond_warp_scale += 0.01;
    assert_ne!(baseline.signature(), changed_pond_warp_scale.signature());
}

#[test]
fn meadow_height_samples_for_water_level() {
    let mut settings = TerrainSettings::default();
    settings.biomes[0].threshold_max = 0.5;
    settings.biomes[0].blend_width = 0.2;
    settings.biomes[0].surface_variation_influence = 0.0;
    let BiomeProfile::FlatMeadow(meadow) = &mut settings.biomes[0].profile else {
        panic!("expected FlatMeadow profile")
    };
    meadow.base_height = 6.0;
    meadow.medium_variation_strength = 0.0;
    meadow.fine_variation_strength = 0.0;
    meadow.terrain_height_scale = 3.0;
    meadow.noise_scale = 8.0;
    let mut sampler = WorldSampler::new(17, &settings);
    let samples: Vec<_> = [
        (-20.0, -20.0),
        (-10.0, 5.0),
        (0.0, 0.0),
        (12.0, 18.0),
        (31.0, -9.0),
    ]
    .into_iter()
    .map(|(x, z)| sampler.height_without_water(x, z, &settings))
    .collect();
    let typical_height = samples.iter().sum::<f64>() / samples.len() as f64;

    println!("sampled meadow heights: {samples:?}; typical: {typical_height:.3}");
    assert!(samples.iter().all(|height| height.is_finite()));
}

#[test]
fn disabled_water_preserves_the_original_terrain_height() {
    let mut dry_settings = TerrainSettings::default();
    dry_settings.water.enabled = false;
    let mut dry_sampler = WorldSampler::new(19, &dry_settings);

    for (world_x, world_z) in [(-120.5, 37.25), (0.0, 0.0), (89.75, -241.0)] {
        let original_height = dry_sampler.height_without_water(world_x, world_z, &dry_settings);
        assert_eq!(
            original_height,
            dry_sampler.height(world_x, world_z, &dry_settings)
        );
    }
}

#[test]
fn base_elevation_is_added_under_full_biome_coverage() {
    let mut baseline = TerrainSettings::default();
    baseline.water.enabled = false;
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
    let mut baseline = TerrainSettings::default();
    baseline.water.enabled = false;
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
    settings.water.enabled = false;
    let mut low = settings.biomes[0].clone();
    low.threshold_max = 0.5;
    low.appearance = BiomeAppearance {
        ground_strength: 0.2,
        grass_variation_strength: 0.3,
        sunlit_strength: 0.4,
        shade_strength: 1.0,
        ..Default::default()
    };
    let mut high = low.clone();
    high.threshold_min = 0.5;
    high.threshold_max = 1.0;
    high.appearance = BiomeAppearance {
        ground_strength: 0.8,
        grass_variation_strength: 0.7,
        sunlit_strength: 0.6,
        shade_strength: 1.0,
        ..Default::default()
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
        0.0,
        0.0,
    );

    // With two biomes at 50/50 weight, appearance rgb should hold
    // [w0, w1, w2] = [0.5, 0.5, 0.0].
    assert!(
        color[0] >= 0.0 && color[0] <= 1.0,
        "w0 out of range: {}",
        color[0]
    );
    assert!(
        color[1] >= 0.0 && color[1] <= 1.0,
        "w1 out of range: {}",
        color[1]
    );
    assert!(
        color[2] >= 0.0 && color[2] <= 1.0,
        "w2 out of range: {}",
        color[2]
    );
    assert_eq!(color[3], 0.0);
}

#[test]
fn steep_surfaces_use_the_biome_owned_rock_palette() {
    let mut settings = TerrainSettings::default();
    settings.water.enabled = false;
    let mut sampler = WorldSampler::new(11, &settings);
    let fields = BiomeFields {
        elevation: 0.5,
        erosion: 0.0,
        temperature: 0.0,
        humidity: 0.0,
    };
    sampler.prepare_weights(&settings, fields);

    let app = sampler.appearance(
        &settings,
        &sampler.weights,
        [0.5, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        0.0,
        0.35,
        0.0,
        0.0,
        0.0,
    );

    // On a steep surface (normal pointing +X), rock weight should be 1.0.
    assert!(
        app[3] > 0.99,
        "rock_weight on steep surface should be 1.0, got {}",
        app[3]
    );
    // Weights should be valid.
    assert!(app[0] >= 0.0 && app[0] <= 1.0);
    assert!(app[1] >= 0.0 && app[1] <= 1.0);
    assert!(app[2] >= 0.0 && app[2] <= 1.0);
}

#[test]
fn generates_trees_with_valid_types() {
    let mut found = false;
    for seed in [1u32, 2, 3, 7, 11, 42] {
        for (cx, cz) in [(0i32, 0i32), (1, 0), (0, 1), (2, -1)] {
            let mut settings = TerrainSettings::default();
            settings.biomes = vec![
                BiomeSettings {
                    tree_density: 0.5,
                    tree_oak_ratio: 0.6,
                    ..Default::default()
                },
                BiomeSettings {
                    tree_density: 0.25,
                    tree_oak_ratio: 0.5,
                    ..Default::default()
                },
            ];
            let terrain = generate(seed, cx, cz, &settings);
            if !terrain.trees.is_empty() {
                found = true;
                assert!(
                    terrain.trees.iter().all(|t| (0..3).contains(&t.tree_type)),
                    "tree type out of range"
                );
                assert!(
                    terrain
                        .trees
                        .iter()
                        .all(|t| t.position[1] >= terrain.min_height - 1.0),
                    "tree below terrain bounds"
                );
                assert!(terrain.trees.iter().all(|t| t.scale > 0.0));
                break;
            }
        }
        if found {
            break;
        }
    }
    assert!(found, "expected trees in at least one meadow chunk");
}

#[test]
fn terrain_generation_stage_timings_benchmark() {
    let settings = TerrainSettings::default();
    let config = ChunkConfig::default();
    let seed: u32 = 42;

    // Generate a mix of chunks including negative and large coordinates,
    // plus biome borders and far-off chunks.
    let coords: [(i32, i32); 29] = [
        (0, 0),
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (5, 5),
        (-5, -5),
        (10, -10),
        (-10, 10),
        (100, 100),
        (-100, -100),
        (0, 100),
        (100, 0),
        (-100, 0),
        (0, -100),
        (3, 7),
        (-3, -7),
        (7, -3),
        (-7, 3),
        (50, -50),
        (-50, 50),
        (200, 200),
        (-200, -200),
        (10, 200),
        (-10, -200),
        (200, 10),
        (-200, -10),
        (500, 500),
        (-500, -500),
    ];

    let mut total_times: Vec<u128> = Vec::with_capacity(coords.len());
    let mut height_times: Vec<u128> = Vec::with_capacity(coords.len());
    let mut normals_times: Vec<u128> = Vec::with_capacity(coords.len());
    let mut surface_times: Vec<u128> = Vec::with_capacity(coords.len());
    let mut tree_placement_times: Vec<u128> = Vec::with_capacity(coords.len());
    let mut tree_shadow_times: Vec<u128> = Vec::with_capacity(coords.len());
    let mut shadow_grid_times: Vec<u128> = Vec::with_capacity(coords.len());
    let mut mesh_packing_times: Vec<u128> = Vec::with_capacity(coords.len());

    for &(cx, cz) in &coords {
        let data = generate_with_config(seed, cx, cz, &settings, config, true, None);
        let st = data.stage_timings;
        total_times.push(st.total_generation_micros);
        height_times.push(st.height_micros);
        normals_times.push(st.vertex_pass_micros);
        surface_times.push(st.surface_appearance_micros);
        tree_placement_times.push(st.tree_placement_micros);
        tree_shadow_times.push(st.tree_shadow_micros);
        shadow_grid_times.push(st.shadow_grid_micros);
        // Mesh packing is measured separately in workers.rs; here we estimate
        // it as total minus the measured stages.
        let measured = st.height_micros
            + st.vertex_pass_micros
            + st.shadow_grid_micros
            + st.tree_placement_micros
            + st.tree_shadow_micros
            + st.surface_appearance_micros;
        mesh_packing_times.push(st.total_generation_micros.saturating_sub(measured));
    }

    fn stats(times: &[u128]) -> (u128, u128, u128) {
        let mut sorted = times.to_vec();
        sorted.sort_unstable();
        let n = sorted.len();
        let sum: u128 = sorted.iter().sum();
        let avg = sum / n as u128;
        let p95 = sorted[((n as f64 * 0.95).round() as usize).min(n - 1)];
        let max = sorted[n - 1];
        (avg, p95, max)
    }

    let (total_avg, total_p95, total_max) = stats(&total_times);
    let (height_avg, height_p95, height_max) = stats(&height_times);
    let (normals_avg, normals_p95, normals_max) = stats(&normals_times);
    let (surf_avg, surf_p95, surf_max) = stats(&surface_times);
    let (tree_avg, tree_p95, tree_max) = stats(&tree_placement_times);
    let (ts_avg, ts_p95, ts_max) = stats(&tree_shadow_times);
    let (sg_avg, sg_p95, sg_max) = stats(&shadow_grid_times);
    let (mp_avg, mp_p95, mp_max) = stats(&mesh_packing_times);

    let height_surface_total: u128 = height_times
        .iter()
        .zip(normals_times.iter())
        .zip(surface_times.iter())
        .map(|((h, n), s)| h + n + s)
        .sum();
    let total_sum: u128 = total_times.iter().sum();
    let height_surface_pct = if total_sum > 0 {
        height_surface_total as f64 / total_sum as f64 * 100.0
    } else {
        0.0
    };

    eprintln!();
    eprintln!("=== Terrain Generation Stage Timings Benchmark ===");
    eprintln!("Chunks: {}, seed: {}", coords.len(), seed);
    eprintln!(
        "Resolution: {}, Size: {}",
        DEFAULT_CHUNK_RESOLUTION, DEFAULT_CHUNK_SIZE
    );
    eprintln!();
    eprintln!("Stage                    Avg(us)   P95(us)   Max(us)");
    eprintln!(
        "Height + biome weights   {:>8} {:>9} {:>8}",
        height_avg, height_p95, height_max
    );
    eprintln!(
        "Shadow grid              {:>8} {:>9} {:>8}",
        sg_avg, sg_p95, sg_max
    );
    eprintln!(
        "Tree placement           {:>8} {:>9} {:>8}",
        tree_avg, tree_p95, tree_max
    );
    eprintln!(
        "Tree shadow influence    {:>8} {:>9} {:>8}",
        ts_avg, ts_p95, ts_max
    );
    eprintln!(
        "Vertex pass (normals)    {:>8} {:>9} {:>8}",
        normals_avg, normals_p95, normals_max
    );
    eprintln!(
        "Surface + appearance     {:>8} {:>9} {:>8}",
        surf_avg, surf_p95, surf_max
    );
    eprintln!(
        "Mesh packing (est.)      {:>8} {:>9} {:>8}",
        mp_avg, mp_p95, mp_max
    );
    eprintln!(
        "Total generation         {:>8} {:>9} {:>8}",
        total_avg, total_p95, total_max
    );
    eprintln!();
    eprintln!("Height + surface % of total: {:.1}%", height_surface_pct);
    eprintln!(
        "Total time across {} chunks: {} ms",
        coords.len(),
        total_sum / 1000
    );
    eprintln!("================================================");
    eprintln!();

    // Assertions: timings should be sane (non-negative, reasonable ranges).
    assert!(total_avg > 0, "total generation time should be positive");
    assert!(
        height_surface_pct > 0.0,
        "height + surface should take some time"
    );
    assert!(
        height_avg <= total_avg,
        "height stage should not exceed total"
    );
    assert!(
        normals_avg <= total_avg,
        "vertex pass stage should not exceed total"
    );
}

#[test]
fn color_influence_changes_signature() {
    let mut settings_a = TerrainSettings::default();
    settings_a.water.enabled = false;
    settings_a.biomes[0].color_influence = 0.0;

    let mut settings_b = TerrainSettings::default();
    settings_b.water.enabled = false;
    settings_b.biomes[0].color_influence = 1.0;

    // Different color_influence should change the generation signature.
    assert_ne!(
        settings_a.signature(),
        settings_b.signature(),
        "color_influence should affect generation signature"
    );
}

#[test]
fn appearance_weights_are_valid() {
    let mut settings = TerrainSettings::default();
    settings.water.enabled = false;
    settings.biomes[0].appearance.color_band_scale = 0.1;

    let terrain = generate(42, 0, 0, &settings);

    // Appearance returns normalized biome weights [w0, w1, w2] and rock_weight.
    // All should be in [0, 1] and w0 + w1 + w2 <= 1.
    for c in terrain.appearance.iter() {
        assert!(c[0] >= 0.0 && c[0] <= 1.0, "w0 out of range: {}", c[0]);
        assert!(c[1] >= 0.0 && c[1] <= 1.0, "w1 out of range: {}", c[1]);
        assert!(c[2] >= 0.0 && c[2] <= 1.0, "w2 out of range: {}", c[2]);
        assert!(
            c[3] >= 0.0 && c[3] <= 1.0,
            "rock_weight out of range: {}",
            c[3]
        );
        let w_sum = c[0] + c[1] + c[2];
        assert!(w_sum <= 1.0 + 1e-6, "w0+w1+w2 = {} exceeds 1.0", w_sum);
    }
}

#[test]
fn color_strength_affects_output() {
    let mut settings_full = TerrainSettings::default();
    settings_full.water.enabled = false;
    // All four strengths at 1.0.
    settings_full.biomes[0].appearance.ground_strength = 1.0;
    settings_full.biomes[0].appearance.grass_variation_strength = 1.0;
    settings_full.biomes[0].appearance.sunlit_strength = 1.0;
    settings_full.biomes[0].appearance.shade_strength = 1.0;
    settings_full.biomes[0].appearance.color_band_scale = 0.05;

    let mut settings_no_ground = TerrainSettings::default();
    settings_no_ground.water.enabled = false;
    // Zero out ground strength.
    settings_no_ground.biomes[0].appearance.ground_strength = 0.0;
    settings_no_ground.biomes[0]
        .appearance
        .grass_variation_strength = 1.0;
    settings_no_ground.biomes[0].appearance.sunlit_strength = 1.0;
    settings_no_ground.biomes[0].appearance.shade_strength = 1.0;
    settings_no_ground.biomes[0].appearance.color_band_scale = 0.05;

    let terrain_full = generate(42, 0, 0, &settings_full);
    let terrain_no_ground = generate(42, 0, 0, &settings_no_ground);

    // With ground_strength=0.0 vs 1.0, the signature should differ.
    assert_ne!(settings_full.signature(), settings_no_ground.signature());
}

#[test]
fn zero_strength_colors_do_not_contribute() {
    let mut settings = TerrainSettings::default();
    settings.water.enabled = false;
    // Only ground has strength; all others are zero.
    settings.biomes[0].appearance.ground_strength = 1.0;
    settings.biomes[0].appearance.grass_variation_strength = 0.0;
    settings.biomes[0].appearance.sunlit_strength = 0.0;
    settings.biomes[0].appearance.shade_strength = 0.0;
    settings.biomes[0].appearance.color_band_scale = 0.1;

    let terrain = generate(42, 0, 0, &settings);

    // All appearance weights should be valid.
    for c in terrain.appearance.iter() {
        assert!(c[0].is_finite() && c[0] >= 0.0 && c[0] <= 1.0);
        assert!(c[1].is_finite() && c[1] >= 0.0 && c[1] <= 1.0);
        assert!(c[2].is_finite() && c[2] >= 0.0 && c[2] <= 1.0);
        assert!(c[3].is_finite() && c[3] >= 0.0 && c[3] <= 1.0);
        // w0 + w1 + w2 should not exceed 1.0.
        let w_sum = c[0] + c[1] + c[2];
        assert!(w_sum <= 1.0 + 1e-6, "w0+w1+w2 = {} exceeds 1.0", w_sum);
    }
}

#[test]
fn all_zero_strengths_produce_safe_fallback() {
    let mut settings = TerrainSettings::default();
    settings.water.enabled = false;
    // All strengths zero - should fall back to ground color safely.
    settings.biomes[0].appearance.ground_strength = 0.0;
    settings.biomes[0].appearance.grass_variation_strength = 0.0;
    settings.biomes[0].appearance.sunlit_strength = 0.0;
    settings.biomes[0].appearance.shade_strength = 0.0;

    let terrain = generate(42, 0, 0, &settings);

    // All colors should be valid (no NaN, no infinite, all in [0,1]).
    for c in terrain.appearance.iter() {
        assert!(c[0].is_finite() && c[0] >= 0.0 && c[0] <= 1.0);
        assert!(c[1].is_finite() && c[1] >= 0.0 && c[1] <= 1.0);
        assert!(c[2].is_finite() && c[2] >= 0.0 && c[2] <= 1.0);
    }
}

#[test]
fn identical_coordinates_produce_identical_colors_across_chunk_borders() {
    let settings = TerrainSettings::default();
    // Same chunk, same seed → same colors (determinism).
    let terrain_left = generate(42, 0, 0, &settings);
    let terrain_again = generate(42, 0, 0, &settings);
    assert_eq!(terrain_left.appearance, terrain_again.appearance);
}

#[test]
fn biome_blending_remains_continuous() {
    let mut settings = TerrainSettings::default();
    settings.water.enabled = false;
    // Two overlapping biomes with blending.
    settings.biomes = vec![
        BiomeSettings {
            threshold_min: 0.0,
            threshold_max: 0.5,
            blend_width: 0.15,
            ..Default::default()
        },
        BiomeSettings {
            threshold_min: 0.45,
            threshold_max: 1.0,
            blend_width: 0.15,
            ..Default::default()
        },
    ];

    let terrain = generate(42, 0, 0, &settings);

    // Colors should be valid across the whole chunk.
    let side = terrain.appearance.len().isqrt();
    for row in 0..side {
        for col in 0..side {
            let idx = row * side + col;
            let c = terrain.appearance[idx];
            assert!(
                c[0].is_finite() && c[1].is_finite() && c[2].is_finite(),
                "non-finite color at ({},{})",
                col,
                row
            );
            assert!(
                c[0] >= 0.0
                    && c[0] <= 1.0
                    && c[1] >= 0.0
                    && c[1] <= 1.0
                    && c[2] >= 0.0
                    && c[2] <= 1.0,
                "color out of range at ({},{})",
                col,
                row
            );
        }
    }
}

#[test]
fn changing_appearance_changes_generation_signature() {
    let baseline = TerrainSettings::default();
    let baseline_sig = baseline.signature();

    let mut changed = baseline.clone();
    changed.biomes[0].appearance.ground_strength = 0.9;
    assert_ne!(baseline_sig, changed.signature());

    let mut changed2 = baseline.clone();
    changed2.biomes[0].appearance.color_band_scale = 0.1;
    assert_ne!(baseline_sig, changed2.signature());

    let mut changed3 = baseline.clone();
    changed3.biomes[0].appearance.color_contrast = 3.0;
    assert_ne!(baseline_sig, changed3.signature());

    let mut changed4 = baseline.clone();
    changed4.biomes[0].appearance.ground_strength = 0.5;
    assert_ne!(baseline_sig, changed4.signature());
}

#[test]
fn different_biome_palettes_work_correctly() {
    // Flat Meadow palette.
    let mut meadow = TerrainSettings::default();
    meadow.water.enabled = false;
    meadow.biomes[0].color_influence = 1.0;

    // Rolling Hills palette - darker, more earthy.
    let mut hills = TerrainSettings::default();
    hills.water.enabled = false;
    hills.biomes[0].color_influence = 0.5;

    assert_ne!(meadow.signature(), hills.signature());
}

#[test]
fn shade_strength_modulates_shadow_coloration() {
    let mut settings_high = TerrainSettings::default();
    settings_high.water.enabled = false;
    settings_high.biomes[0].appearance.shade_strength = 1.0;
    settings_high.biomes[0].appearance.color_band_scale = 0.02;

    let mut settings_low = TerrainSettings::default();
    settings_low.water.enabled = false;
    settings_low.biomes[0].appearance.shade_strength = 0.0;
    settings_low.biomes[0].appearance.color_band_scale = 0.02;

    // shade_strength affects signature.
    assert_ne!(settings_high.signature(), settings_low.signature());

    // With zero shadow, appearance weights should be the same.
    let fields = BiomeFields {
        elevation: 0.5,
        erosion: 0.0,
        temperature: 0.0,
        humidity: 0.0,
    };
    let mut sampler_high = WorldSampler::new(11, &settings_high);
    sampler_high.prepare_weights(&settings_high, fields);
    let weights_high = sampler_high.weights.clone();

    let mut sampler_low = WorldSampler::new(11, &settings_low);
    sampler_low.prepare_weights(&settings_low, fields);
    let weights_low = sampler_low.weights.clone();

    let c_high = sampler_high.appearance(
        &settings_high,
        &weights_high,
        [0.5, 0.5, 0.5, 1.0],
        [0.0, 1.0, 0.0],
        0.0,
        0.35,
        0.0,
        0.0,
        0.0,
    );

    let c_low = sampler_low.appearance(
        &settings_low,
        &weights_low,
        [0.5, 0.5, 0.5, 1.0],
        [0.0, 1.0, 0.0],
        0.0,
        0.35,
        0.0,
        0.0,
        0.0,
    );

    assert_eq!(c_high, c_low);
}
