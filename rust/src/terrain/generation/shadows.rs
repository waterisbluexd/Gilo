use super::{TerrainSettings, config::WORLD_SCALE, sampler::WorldSampler};

pub(super) const SHADOW_STRIDE: usize = 4;
pub(super) const SHADOW_MARGIN: usize = 2;
const SHADOW_RAY_STEPS: usize = 6;

pub(super) fn build_shadow_grid(
    sampler: &mut WorldSampler,
    settings: &TerrainSettings,
    origin_x: f64,
    origin_z: f64,
    spacing: f64,
    resolution: usize,
) -> (Vec<f32>, usize) {
    let light = normalize([-0.45_f64, 0.62, -0.55]);
    let shadow_side = resolution / SHADOW_STRIDE + 3;
    let mut shadow_samples = vec![0.0_f32; shadow_side * shadow_side];
    for shadow_row in 0..shadow_side {
        let grid_row = shadow_row as i64 * SHADOW_STRIDE as i64 - SHADOW_MARGIN as i64;
        let world_z = origin_z + grid_row as f64 * spacing;
        for shadow_column in 0..shadow_side {
            let grid_column = shadow_column as i64 * SHADOW_STRIDE as i64 - SHADOW_MARGIN as i64;
            let world_x = origin_x + grid_column as f64 * spacing;
            let terrain_height = sampler.height_without_water(world_x, world_z, settings);
            let mut in_shadow = false;
            for step in 1..=SHADOW_RAY_STEPS {
                let distance = step as f64 * 1.5 / WORLD_SCALE;
                let sample_x = world_x + light[0] * distance;
                let sample_z = world_z + light[2] * distance;
                let ray_height = terrain_height + light[1] * distance;
                if sampler.height_without_water(sample_x, sample_z, settings)
                    > ray_height + 0.1 / WORLD_SCALE
                {
                    in_shadow = true;
                    break;
                }
            }
            shadow_samples[shadow_row * shadow_side + shadow_column] =
                if in_shadow { 1.0 } else { 0.0 };
        }
    }
    (shadow_samples, shadow_side)
}

pub(super) fn sample_shadow_grid(shadows: &[f32], side: usize, x: f64, z: f64) -> f32 {
    let x = x.clamp(0.0, side as f64 - 1.001);
    let z = z.clamp(0.0, side as f64 - 1.001);
    let x0 = x.floor() as usize;
    let z0 = z.floor() as usize;
    let tx = x - x0 as f64;
    let tz = z - z0 as f64;
    let top = shadows[z0 * side + x0] as f64
        + (shadows[z0 * side + x0 + 1] - shadows[z0 * side + x0]) as f64 * tx;
    let bottom = shadows[(z0 + 1) * side + x0] as f64
        + (shadows[(z0 + 1) * side + x0 + 1] - shadows[(z0 + 1) * side + x0]) as f64 * tx;
    (top + (bottom - top) * tz) as f32
}

fn normalize(vector: [f64; 3]) -> [f64; 3] {
    let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
    [vector[0] / length, vector[1] / length, vector[2] / length]
}
