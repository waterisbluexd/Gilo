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
        edge_curvature: f32,
        world_x: f64,
        world_z: f64,
    ) -> [f32; 4] {
        let mut color = [0.0_f32; 3];
        let mut rock_weight = 0.0_f32;
        let mut total_weight = 0.0_f32;

        // Pre-compute per-biome band noise to avoid redundant calculations.
        // Each biome uses its own color_band_scale for independent patch sizes.
        let mut band_noises: Vec<f32> = Vec::with_capacity(settings.biomes.len());
        for biome in settings.biomes.iter() {
            let scale = biome.appearance.color_band_scale.clamp(0.001, 1.0);
            let band_noise =
                self.noise
                    .fbm(world_x * scale as f64, world_z * scale as f64) as f32;
            band_noises.push(band_noise);
        }

        for (biome_idx, (biome, biome_weight)) in settings
            .biomes
            .iter()
            .zip(weights.iter().copied())
            .enumerate()
        {
            let biome_weight = biome_weight as f32;
            if biome_weight <= 0.0 {
                continue;
            }
            let appearance = biome.appearance;
            let contrast = appearance.color_contrast.clamp(0.1, 4.0);
            let band_noise = band_noises[biome_idx];

            // fbm returns [0,1]. Scale to [0,4] for four color bands.
            // Band = floor(quarter) % 4, fract = quarter - floor(quarter).
            // Within each band unit, two adjacent colors blend via smoothstep.
            // Contrast controls transition sharpness. No dead zones — every
            // quarter value has at least one color with non-zero weight.
            let quarter = band_noise * 4.0;
            let band = (quarter as i32).rem_euclid(4) as f32;
            let fract = quarter - quarter.floor();

            // Contrast sharpens the transition: edge_w narrows as contrast rises.
            let edge_w = 0.15 / contrast;
            let t = if 1.0 - 2.0 * edge_w > 0.0 {
                let ft = ((fract - edge_w) / (1.0 - 2.0 * edge_w)).clamp(0.0, 1.0);
                ft * ft * (3.0 - 2.0 * ft)
            } else {
                // Very high contrast — near step function at fract=0.5
                if fract < 0.5 { 0.0 } else { 1.0 }
            };

            let mut ground_w = 0.0_f32;
            let mut grass_w = 0.0_f32;
            let mut sunlit_w = 0.0_f32;
            let mut shade_w = 0.0_f32;

            match band as i32 {
                0 => {
                    ground_w = (1.0 - t) * appearance.ground_strength;
                    grass_w = t * appearance.grass_variation_strength;
                }
                1 => {
                    grass_w = (1.0 - t) * appearance.grass_variation_strength;
                    sunlit_w = t * appearance.sunlit_strength;
                }
                2 => {
                    sunlit_w = (1.0 - t) * appearance.sunlit_strength;
                    shade_w = t * appearance.shade_strength;
                }
                3 => {
                    shade_w = (1.0 - t) * appearance.shade_strength;
                    ground_w = t * appearance.ground_strength;
                }
                _ => {}
            }

            // golden_coverage biases toward grass_variation/sunlit (golden/grassy look).
            // Shifts a fraction of ground's weight to grass/sunlit proportional to
            // their strengths. If both are zero, ground weight simply decreases.
            if appearance.ground_strength > 0.0 {
                let golden_shift = golden_coverage_of(biome) * 0.3;
                let shift = ground_w * golden_shift;
                ground_w = ground_w - shift;
                grass_w = grass_w + shift * appearance.grass_variation_strength;
                sunlit_w = sunlit_w + shift * appearance.sunlit_strength;
            }

            // surface_variation_influence adds noise-based color jitter on top of bands.
            let variation = biome.surface_variation_influence as f32;
            if variation > 0.0 {
                let var_signal = self.noise.fbm(world_x * 0.3, world_z * 0.3) as f32;
                let var_offset = (var_signal - 0.5) * variation * 0.15;
                ground_w = (ground_w + var_offset).max(0.0);
                grass_w = (grass_w + var_offset).max(0.0);
                sunlit_w = (sunlit_w + var_offset).max(0.0);
                shade_w = (shade_w + var_offset).max(0.0);
            }

            // edge_curvature shifts toward shade at convex edges (positive curvature)
            // and toward sunlit at concave areas (negative curvature).
            let curv_influence = edge_curvature.clamp(-0.5, 0.5);
            if curv_influence > 0.0 {
                shade_w = shade_w + curv_influence * appearance.shade_strength * 0.2;
                sunlit_w = (sunlit_w - curv_influence * appearance.sunlit_strength * 0.1).max(0.0);
            } else {
                sunlit_w = sunlit_w + (-curv_influence) * appearance.sunlit_strength * 0.1;
                shade_w = (shade_w + curv_influence * appearance.shade_strength * 0.1).max(0.0);
            }

            let total_w = ground_w + grass_w + sunlit_w + shade_w;

            // Do NOT normalize by total_w: that would cancel strength adjustments
            // when only one band is active (e.g. ground_strength=0.5 alone would
            // still produce full ground color after 0.5/0.5=1.0 normalization).
            // Instead, sum weighted colors directly. Strength directly controls
            // color intensity: 0.0 = no influence, 1.0 = full influence.
            // When total_w == 0 (no band active at this pixel), fall back to a
            // darkened ground color so zero-strength colors don't leak into
            // other bands. All-zero strengths produce a dark safe fallback.
            let base_color = if total_w > 0.0 {
                [
                    (appearance.ground[0] * ground_w
                        + appearance.grass_variation[0] * grass_w
                        + appearance.sunlit[0] * sunlit_w
                        + appearance.shade[0] * shade_w)
                        .clamp(0.0, 1.0),
                    (appearance.ground[1] * ground_w
                        + appearance.grass_variation[1] * grass_w
                        + appearance.sunlit[1] * sunlit_w
                        + appearance.shade[1] * shade_w)
                        .clamp(0.0, 1.0),
                    (appearance.ground[2] * ground_w
                        + appearance.grass_variation[2] * grass_w
                        + appearance.sunlit[2] * sunlit_w
                        + appearance.shade[2] * shade_w)
                        .clamp(0.0, 1.0),
                    1.0,
                ]
            } else {
                // Darkened ground as safe fallback — never full strength.
                [
                    appearance.ground[0] * 0.1,
                    appearance.ground[1] * 0.1,
                    appearance.ground[2] * 0.1,
                    1.0,
                ]
            };

            // Shadow darkening: shade_strength modulates how much shadow
            // darkens the color. Higher shade_strength = stronger shadow effect.
            let shadow_weight = (shadow * 0.35 * appearance.shade_strength).clamp(0.0, 0.85);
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

/// Return the golden_coverage for a biome's profile.
/// FlatMeadow exposes it via profile; RollingHills defaults to 0.0.
fn golden_coverage_of(biome: &crate::terrain::biomes::biome_settings::BiomeSettings) -> f32 {
    match &biome.profile {
        BiomeProfile::FlatMeadow(profile) => profile.golden_coverage as f32,
        BiomeProfile::RollingHills(_) => 0.0,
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
