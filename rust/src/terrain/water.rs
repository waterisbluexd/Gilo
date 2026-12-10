use crate::{terrain::biomes::biome_settings::WaterSettings, terrain::noise::ValueNoise2};

pub fn apply_water_height(
    terrain_height: f64,
    world_x: f64,
    world_z: f64,
    noise: &ValueNoise2,
    settings: WaterSettings,
) -> f64 {
    if !settings.enabled {
        return terrain_height;
    }

    let level = settings.water_level;
    if terrain_height > level + settings.low_ground_end_offset {
        return terrain_height;
    }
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
    _noise: &ValueNoise2,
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
    if low_ground <= 0.0 {
        return terrain_height;
    }

    // Cell-based pond placement: one candidate pond per cell, jittered center,
    // bounded radius. Size is controlled by pond_radius (independent of depth).
    // A per-cell existence check (pond_density) keeps ponds sparse so there is
    // at most one pond per cell and not every cell gets one.
    let cell_size = settings.pond_cell_size;
    let max_radius = cell_size * settings.pond_radius;
    let half_jitter = cell_size * 0.5 * settings.pond_center_jitter;
    let cell_x = (world_x / cell_size).floor() as i64;
    let cell_z = (world_z / cell_size).floor() as i64;

    // Per-cell existence: only a fraction of cells get a pond.
    let cell_exists = settings.pond_density > 0.0
        && pond_hash(cell_x, cell_z) < settings.pond_density;

    let mut cell_weight = 0.0;
    if cell_exists && max_radius > 0.0 {
        for dz in -1..=1i64 {
            for dx in -1..=1i64 {
                let cx = cell_x + dx;
                let cz = cell_z + dz;
                let jx = pond_hash(cx, cz) * 2.0 - 1.0;
                let jz = pond_hash(cz, cx) * 2.0 - 1.0;
                let nx = cx as f64 * cell_size + jx * half_jitter;
                let nz = cz as f64 * cell_size + jz * half_jitter;
                let dist = ((world_x - nx).powi(2) + (world_z - nz).powi(2)).sqrt();
                if dist <= max_radius {
                    let w = 1.0 - dist / max_radius;
                    if w > cell_weight {
                        cell_weight = w;
                    }
                }
            }
        }
    }
    // Pond size is set by cell_weight (radius). Depth is set by pond_depth.
    // Ponds are circular with jittered centres; one candidate per cell max.
    let pond_weight = cell_weight * low_ground;
    let pond_weight = smooth_weight(pond_weight);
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
    let river_weight = smooth_weight(river_weight);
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

fn smooth_weight(weight: f64) -> f64 {
    weight * weight * (3.0 - 2.0 * weight)
}

fn pond_hash(x: i64, z: i64) -> f64 {
    let mut value = (x as u32).wrapping_mul(73_856_093)
        ^ (z as u32).wrapping_mul(19_349_663);
    value = (value ^ (value >> 15)).wrapping_mul(2_246_822_519);
    ((value ^ (value >> 13)) & 4095) as f64 / 4095.0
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

    #[test]
    fn ponds_are_sparse_on_flat_low_ground() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.river_spacing = 100_000.0;
        settings.river_offset = 50_000.0;
        settings.pond_cell_size = 2.0;
        settings.pond_radius = 0.1;
        settings.pond_density = 1.0;
        let settings = settings.sanitized();
        let terrain_height = settings.water_level + settings.low_ground_start_offset;
        let mut carved = 0;
        let mut samples = 0;

        for step_x in 0..400 {
            for step_z in 0..400 {
                let world_x = step_x as f64 * 0.5;
                let world_z = step_z as f64 * 0.5;
                let height =
                    apply_pond_river_height(terrain_height, world_x, world_z, &noise, settings);
                if height < settings.water_level {
                    carved += 1;
                }
                samples += 1;
            }
        }

        let carved_fraction = carved as f64 / samples as f64;
        assert!(
            (0.003..=0.05).contains(&carved_fraction),
            "expected sparse pond coverage, got {:.2}%",
            carved_fraction * 100.0
        );
    }

    #[test]
    fn no_carved_pond_region_is_wider_than_twelve_units() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.river_spacing = 100_000.0;
        settings.river_offset = 50_000.0;
        let settings = settings.sanitized();
        let terrain_height = settings.water_level + settings.low_ground_start_offset;
        let grid_size = 400;
        let mut carved = vec![false; grid_size * grid_size];

        for step_x in 0..grid_size {
            for step_z in 0..grid_size {
                let world_x = step_x as f64 * 0.5;
                let world_z = step_z as f64 * 0.5;
                let height =
                    apply_pond_river_height(terrain_height, world_x, world_z, &noise, settings);
                carved[step_z * grid_size + step_x] = height < settings.water_level;
            }
        }

        let mut visited = vec![false; carved.len()];
        let mut queue = Vec::new();
        for start in 0..carved.len() {
            if !carved[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            queue.push(start);
            let mut min_x = start % grid_size;
            let mut max_x = min_x;
            let mut min_z = start / grid_size;
            let mut max_z = min_z;

            while let Some(index) = queue.pop() {
                let x = index % grid_size;
                let z = index / grid_size;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_z = min_z.min(z);
                max_z = max_z.max(z);

                for (next_x, next_z) in [
                    (x.wrapping_sub(1), z),
                    (x + 1, z),
                    (x, z.wrapping_sub(1)),
                    (x, z + 1),
                ] {
                    if next_x >= grid_size || next_z >= grid_size {
                        continue;
                    }
                    let next = next_z * grid_size + next_x;
                    if carved[next] && !visited[next] {
                        visited[next] = true;
                        queue.push(next);
                    }
                }
            }

            let width_x = (max_x - min_x + 1) as f64 * 0.5;
            let width_z = (max_z - min_z + 1) as f64 * 0.5;
            assert!(
                width_x <= 12.0 && width_z <= 12.0,
                "carved region reached {:.1} by {:.1} units",
                width_x,
                width_z
            );
        }
    }

    #[test]
    fn pond_cross_section_has_a_gentle_rim_slope() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.river_spacing = 100_000.0;
        settings.river_offset = 50_000.0;
        settings.pond_cell_size = 20.0;
        settings.pond_radius = 0.3;
        settings.pond_density = 1.0;
        let settings = settings.sanitized();
        let terrain_height = settings.water_level + settings.low_ground_start_offset;
        let z = 17.0;
        let mut heights = Vec::new();

        for step in 0..=2_000 {
            let x = step as f64 * 0.1;
            heights.push(apply_pond_river_height(
                terrain_height,
                x,
                z,
                &noise,
                settings,
            ));
        }

        assert!(
            heights.iter().any(|height| *height < settings.water_level),
            "the sample line must cross at least one pond"
        );
        let max_slope = heights
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs() / 0.1)
            .fold(0.0_f64, f64::max);
        assert!(max_slope < 0.6, "maximum pond rim slope was {max_slope:.3}");
    }
}
