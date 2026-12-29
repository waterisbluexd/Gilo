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

        // Large, irregular organic band noise shared by all biomes at the same
        // world position — guarantees chunk-border continuity.
        let band_noise = self.noise.fbm(world_x * 0.05, world_z * 0.05) as f32;
        let quarter = band_noise * 4.0;

        for (biome, biome_weight) in settings.biomes.iter().zip(weights.iter().copied()) {
            let biome_weight = biome_weight as f32;
            if biome_weight <= 0.0 {
                continue;
            }
            let appearance = biome.appearance;
            let contrast = appearance.color_contrast.clamp(0.1, 4.0);

            // Smoothstep edges narrow as contrast increases — sharper bands.
            let edge_w = 0.18 / contrast;
            let r0 = smoothstep(0.0 - edge_w, 0.0 + edge_w, quarter);
            let r1 = smoothstep(1.0 - edge_w, 1.0 + edge_w, quarter);
            let r2 = smoothstep(2.0 - edge_w, 2.0 + edge_w, quarter);
            let r3 = smoothstep(3.0 - edge_w, 3.0 + edge_w, quarter);

            // Four organic color bands mapped across the noise range.
            let ground_w = (1.0 - r1) * (1.0 - r0) * appearance.ground_strength;
            let grass_w = (r1 - r2) * appearance.grass_variation_strength;
            let sunlit_w = (r2 - r3) * appearance.sunlit_strength;
            let shade_w = r3 * appearance.shade_strength;

            let total_w = ground_w + grass_w + sunlit_w + shade_w;
            let base_color = if total_w > 0.0 {
                [
                    (appearance.ground[0] * ground_w
                        + appearance.grass_variation[0] * grass_w
                        + appearance.sunlit[0] * sunlit_w
                        + appearance.shade[0] * shade_w)
                        / total_w,
                    (appearance.ground[1] * ground_w
                        + appearance.grass_variation[1] * grass_w
                        + appearance.sunlit[1] * sunlit_w
                        + appearance.shade[1] * shade_w)
                        / total_w,
                    (appearance.ground[2] * ground_w
                        + appearance.grass_variation[2] * grass_w
                        + appearance.sunlit[2] * sunlit_w
                        + appearance.shade[2] * shade_w)
                        / total_w,
                    1.0,
                ]
            } else {
                appearance.ground
            };

            // Shadow darkening — keeps soothing separation without neon shifts.
            let shadow_weight = (shadow * 0.35).clamp(0.0, 0.85);
            let lit_color = mix_color(base_color, appearance.shade, shadow_weight);

            // Rock mixing — unchanged behavior, preserves rock/sand/water.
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
                .unwrap_or([0.3451, 0.6314, 0.1804, 1.0]);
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
