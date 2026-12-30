use super::{TerrainSettings, sampler::WorldSampler};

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
        _settings: &TerrainSettings,
        weights: &[f64],
        surface: [f32; 4],
        normal: [f32; 3],
        _shadow: f32,
        _height: f32,
        _edge_curvature: f32,
        _world_x: f64,
        _world_z: f64,
    ) -> [f32; 4] {
        // CUSTOM0.rgb = normalized weights of biomes 0, 1, 2.
        // CUSTOM0.a = rock weight.
        // Biome 3 weight = remainder (computed in shader as 1.0 - w0 - w1 - w2).
        let w0 = weights.get(0).copied().unwrap_or(0.0) as f32;
        let w1 = weights.get(1).copied().unwrap_or(0.0) as f32;
        let w2 = weights.get(2).copied().unwrap_or(0.0) as f32;

        let total_w = w0 + w1 + w2;
        let (w0, w1, w2) = if total_w <= 0.0 {
            (1.0, 0.0, 0.0)
        } else if total_w > 1.0 {
            (w0 / total_w, w1 / total_w, w2 / total_w)
        } else {
            (w0, w1, w2)
        };

        // Rock weight from surface slope and height (preserves existing behavior).
        let rock_threshold = 0.84 + (surface[1] - 0.5) * 0.06;
        let rock_weight = (1.0
            - smoothstep(rock_threshold - 0.035, rock_threshold + 0.035, normal[1]))
        .clamp(0.0, 1.0);

        [w0, w1, w2, rock_weight]
    }
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
