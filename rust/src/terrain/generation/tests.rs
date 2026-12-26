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
        let west = generate_with_config(23, -3, 2, &settings, config, false);
        let east = generate_with_config(23, -2, 2, &settings, config, false);
        let north = generate_with_config(23, -3, 1, &settings, config, false);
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

    let color = sampler.appearance(
        &settings,
        &sampler.weights,
        [0.5, 0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        0.0,
        0.35,
        0.0,
    );

    let BiomeProfile::FlatMeadow(profile) = &settings.biomes[0].profile else {
        panic!("expected FlatMeadow profile")
    };
    assert!(color[3] > 0.99);
    assert!((color[0] - profile.rock_base_color[0]).abs() < 1e-6);
    assert!((color[1] - profile.rock_base_color[1]).abs() < 1e-6);
    assert!((color[2] - profile.rock_base_color[2]).abs() < 1e-6);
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
