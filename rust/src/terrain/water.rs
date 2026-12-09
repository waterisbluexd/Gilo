use crate::{terrain::biomes::biome_settings::WaterSettings, terrain::noise::ValueNoise2};

pub fn apply_water_height(
    terrain_height: f64,
    world_x: f64,
    world_z: f64,
    noise: &ValueNoise2,
    settings: WaterSettings,
) -> f64 {
    let settings = settings.sanitized();
    if !settings.enabled {
        return terrain_height;
    }

    let level = settings.water_level;
    let river_height = apply_pond_river_height(terrain_height, world_x, world_z, noise, settings);
    let ocean_signal = noise.fbm(world_x * 0.004 + 100.0, world_z * 0.004 + 100.0);
    let ocean_weight = 1.0
        - smoothstep(
            settings.ocean_threshold_low,
            settings.ocean_threshold_high,
            ocean_signal,
        );
    lerp(river_height, level - settings.ocean_depth, ocean_weight)
}

fn apply_pond_river_height(
    terrain_height: f64,
    world_x: f64,
    world_z: f64,
    noise: &ValueNoise2,
    settings: WaterSettings,
) -> f64 {
    let level = settings.water_level;
    let land_height = terrain_height.max(level + 0.15);
    let low_ground = 1.0
        - smoothstep(
            level + settings.low_ground_start_offset,
            level + settings.low_ground_end_offset,
            land_height,
        );
    let pond_signal = noise.noise(world_x * 0.05 + 40.0, world_z * 0.05 + 70.0);
    let pond_weight = smoothstep(
        settings.pond_threshold_low,
        settings.pond_threshold_high,
        pond_signal,
    ) * low_ground;
    let pond_height = lerp(land_height, level - settings.pond_depth, pond_weight);

    let bend = 14.0 * (world_z * 0.045).sin() + 6.0 * (world_z * 0.11 + 1.7).sin();
    let river_distance = (world_x - bend - settings.river_offset)
        .rem_euclid(settings.river_spacing)
        .min(
            settings.river_spacing
                - (world_x - bend - settings.river_offset).rem_euclid(settings.river_spacing),
        );
    let river_weight =
        (1.0 - smoothstep(
            settings.river_threshold_inner,
            settings.river_threshold_outer,
            river_distance,
        )) * low_ground;
    let river_height = lerp(pond_height, level - settings.river_depth, river_weight);
    river_height
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::apply_pond_river_height;
    use crate::terrain::{biomes::biome_settings::WaterSettings, noise::ValueNoise2};

    #[test]
    fn ponds_and_rivers_do_not_carve_above_low_ground_limit() {
        let noise = ValueNoise2::new(17);
        let settings = WaterSettings::default();
        let land_height = settings.water_level + settings.low_ground_end_offset + 0.5;

        assert_eq!(
            apply_pond_river_height(land_height, 11.0, 24.0, &noise, settings),
            land_height
        );
        assert_eq!(
            apply_pond_river_height(land_height, settings.river_offset, 0.0, &noise, settings,),
            land_height
        );
    }
}
