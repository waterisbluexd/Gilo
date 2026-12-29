use super::{TerrainSettings, sampler::WorldSampler};
use crate::terrain::biomes::biome_settings::BiomeProfile;

impl WorldSampler {
    pub(super) fn surface_data(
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

    pub(super) fn appearance(
        &self,
        settings: &TerrainSettings,
        weights: &[f64],
        surface: [f32; 4],
        normal: [f32; 3],
        shadow: f32,
        height: f32,
        _edge_curvature: f32,
        world_x: f64,
        world_z: f64,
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

            // Hard threshold-based region selection using deterministic
            // world-space noise. Each biome uses its own color_band_scale
            // for independent patch sizes — lower values = larger patches.
            let scale = appearance.color_band_scale.clamp(0.001, 1.0);
            let region_noise =
                self.noise
                    .fbm(world_x * scale as f64, world_z * scale as f64) as f32;

            // Map noise [0,1] to hard regions:
            //   Ground: 0.00–0.65 (65%)
            //   Grass variation: 0.65–0.90 (25%)
            //   Shade: 0.90–1.00 (10%)
            // No blending between regions — each vertex gets one solid color.
            let selected_color = if region_noise < 0.65 {
                appearance.ground
            } else if region_noise < 0.90 {
                appearance.grass_variation
            } else {
                appearance.shade
            };

            // Apply strengths: strength controls how much of the selected
            // region's color is used. At 0.0 the color contributes nothing
            // (falls back to ground at reduced intensity). At 1.0 full color.
            // This avoids dark patches — zero-strength colors simply don't
            // appear, ground fills in instead.
            let ground_strength = appearance.ground_strength.clamp(0.0, 1.0);
            let grass_strength = appearance.grass_variation_strength.clamp(0.0, 1.0);
            let shade_strength = appearance.shade_strength.clamp(0.0, 1.0);

            let mut region_w = 1.0; // always one region is selected
            if region_noise >= 0.65 && region_noise < 0.90 && grass_strength < 1.0 {
                region_w = grass_strength;
            } else if region_noise >= 0.90 && shade_strength < 1.0 {
                region_w = shade_strength;
            } else if region_noise < 0.65 && ground_strength < 1.0 {
                region_w = ground_strength;
            }

            // Blend selected color with ground at reduced strength.
            // Zero-strength colors don't contribute at full intensity — they
            // fall back to dimmed ground instead of black patches.
            let base_color = if region_w <= 0.0 {
                [
                    appearance.ground[0] * 0.3,
                    appearance.ground[1] * 0.3,
                    appearance.ground[2] * 0.3,
                    1.0,
                ]
            } else if region_w < 1.0 {
                mix_color(selected_color, appearance.ground, 1.0 - region_w)
            } else {
                selected_color
            };

            // Shadow darkening: shade_strength modulates shadow effect.
            // At shade_strength=0.0 shadow has no effect on color.
            let shadow_weight = (shadow * 0.35 * shade_strength).clamp(0.0, 0.85);
            let lit_color = mix_color(base_color, appearance.shade, shadow_weight);

            // Rock mixing — preserves existing rock/sand/water behavior.
            let (rock_base, rock_secondary) = match &biome.profile {
                BiomeProfile::FlatMeadow(profile) => {
                    (profile.rock_base_color, profile.rock_secondary_color)
                }
                BiomeProfile::RollingHills(_) => {
                    ([0.5843, 0.5725, 0.5686, 1.0], [0.6196, 0.5569, 0.4824, 1.0])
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
            let biome_color = mix_color(lit_color, rock_color, rock_mix);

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
                .map(|biome| biome.appearance.ground)
                .unwrap_or([0.522, 0.549, 0.176, 1.0]);
            for channel in 0..3 {
                color[channel] += fallback[channel] * (1.0 - total_weight);
            }
        }
        if settings.water.enabled {
            let near_water = 1.0
                - smoothstep(
                    settings.water.water_level as f32,
                    settings.water.water_level as f32 + 0.15,
                    height,
                );
            let gentle_slope = if normal[1] > 0.9 { 1.0 } else { 0.0 };
            let sand_weight = near_water * gentle_slope;
            let sand_color = [0.72, 0.63, 0.43];
            for channel in 0..3 {
                color[channel] = mix(color[channel], sand_color[channel], sand_weight);
            }
        }
        [color[0], color[1], color[2], rock_weight.clamp(0.0, 1.0)]
    }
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
