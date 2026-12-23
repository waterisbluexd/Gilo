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
            let variation = biome.surface_variation_influence as f32;
            let gold_signal = (surface[0] - 0.5) * 1.1 * variation
                + ((height - 0.35) * 0.6).clamp(-0.3, 0.3)
                + edge_curvature.clamp(-0.2, 0.2);
            let golden_coverage = match &biome.profile {
                BiomeProfile::FlatMeadow(profile) => profile.golden_coverage as f32,
                BiomeProfile::RollingHills(_) => 0.0,
            };
            let gold_threshold = 0.35 - golden_coverage * 0.7;
            let gold_weight =
                smoothstep(gold_threshold - 0.045, gold_threshold + 0.045, gold_signal);
            let ground = mix_color(appearance.base, appearance.secondary, gold_weight);
            let green_shadow =
                (1.0 - gold_weight) * (1.0 - smoothstep(-0.18, -0.10, edge_curvature)) * 0.8;
            let shadow_weight = (shadow * 0.35 + green_shadow).clamp(0.0, 0.85);
            let lit_ground = mix_color(ground, appearance.shadow, shadow_weight);
            let highlight_weight = smoothstep(0.975, 0.995, surface[1])
                * normal[1].clamp(0.0, 1.0)
                * (1.0 - shadow * 0.5);
            let ground_color = mix_color(lit_ground, appearance.highlight, highlight_weight);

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
            let biome_color = mix_color(ground_color, rock_color, rock_mix);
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
                .map(|biome| biome.appearance.base)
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
