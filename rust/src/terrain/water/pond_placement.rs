use crate::terrain::noise::ValueNoise2;

pub fn compute_pond_weight(
    world_x: f64,
    world_z: f64,
    noise: &ValueNoise2,
    settings: &crate::terrain::biomes::biome_settings::WaterSettings,
) -> f64 {
    let cell_size = settings.pond_cell_size;
    let max_radius = cell_size * settings.pond_radius;
    let max_half_jitter = (cell_size * 1.5 - max_radius).max(0.0);
    let half_jitter = (cell_size * 0.5 * settings.pond_center_jitter).min(max_half_jitter);
    let cell_x = (world_x / cell_size).floor() as i64;
    let cell_z = (world_z / cell_size).floor() as i64;
    if max_radius <= 0.0 || settings.pond_density <= 0.0 {
        return 0.0;
    }

    let warp_scale = settings.pond_warp_scale;
    let warp_strength = settings.pond_warp_strength;
    let warped_x = world_x
        + (noise.noise(world_x * warp_scale + 11.0, world_z * warp_scale + 5.0) - 0.5)
            * 2.0
            * warp_strength;
    let warped_z = world_z
        + (noise.noise(world_x * warp_scale + 31.0, world_z * warp_scale + 47.0) - 0.5)
            * 2.0
            * warp_strength;

    let mut cell_weight: f64 = 0.0;
    for dz in -1..=1i64 {
        for dx in -1..=1i64 {
            let cx = cell_x + dx;
            let cz = cell_z + dz;
            if salted_hash(cx, cz, 0) >= settings.pond_density {
                continue;
            }

            let jx = salted_hash(cx, cz, 1) * 2.0 - 1.0;
            let jz = salted_hash(cx, cz, 2) * 2.0 - 1.0;
            let radius = max_radius * (0.6 + 0.4 * salted_hash(cx, cz, 3));
            let nx = (cx as f64 + 0.5) * cell_size + jx * half_jitter;
            let nz = (cz as f64 + 0.5) * cell_size + jz * half_jitter;
            let dist = ((warped_x - nx).powi(2) + (warped_z - nz).powi(2)).sqrt();
            if dist <= radius {
                cell_weight = cell_weight.max(1.0 - dist / radius);
            }
        }
    }
    cell_weight
}

pub fn salted_hash(x: i64, z: i64, salt: u32) -> f64 {
    let mut value =
        (x as u32).wrapping_mul(73_856_093) ^ (z as u32).wrapping_mul(19_349_663) ^ salt;
    value = (value ^ (value >> 15)).wrapping_mul(2_246_822_519);
    ((value ^ (value >> 13)) & 4095) as f64 / 4095.0
}

#[cfg(test)]
mod tests {
    use super::{compute_pond_weight, salted_hash};
    use crate::terrain::{biomes::biome_settings::WaterSettings, noise::ValueNoise2};

    #[test]
    fn pond_regions_stay_within_radius_and_warp_margin() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 0.35;
        let settings = settings.sanitized();
        let cell_size = settings.pond_cell_size;
        let max_radius = cell_size * settings.pond_radius;

        let isolated_cell = (-20..20).find_map(|cz| {
            (-20..20).find_map(|cx| {
                if salted_hash(cx, cz, 0) >= settings.pond_density {
                    return None;
                }
                let neighbours_clear = (-1..=1).all(|dz| {
                    (-1..=1).all(|dx| {
                        (dx == 0 && dz == 0)
                            || salted_hash(cx + dx, cz + dz, 0) >= settings.pond_density
                    })
                });
                neighbours_clear.then_some((cx, cz))
            })
        });
        let (cell_x, cell_z) = isolated_cell.expect("expected an isolated pond cell");
        let half_jitter = cell_size * 0.5 * settings.pond_center_jitter;
        let center_x = (cell_x as f64 + 0.5) * cell_size
            + (salted_hash(cell_x, cell_z, 1) * 2.0 - 1.0) * half_jitter;
        let center_z = (cell_z as f64 + 0.5) * cell_size
            + (salted_hash(cell_x, cell_z, 2) * 2.0 - 1.0) * half_jitter;
        let extent = max_radius + settings.pond_warp_strength + 0.2;
        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_z = f64::INFINITY;
        let mut max_z = f64::NEG_INFINITY;

        let mut z = center_z - extent;
        while z <= center_z + extent {
            let mut x = center_x - extent;
            while x <= center_x + extent {
                if compute_pond_weight(x, z, &noise, &settings) > 0.0 {
                    min_x = min_x.min(x);
                    max_x = max_x.max(x);
                    min_z = min_z.min(z);
                    max_z = max_z.max(z);
                }
                x += 0.1;
            }
            z += 0.1;
        }

        let maximum_width = 2.0 * max_radius + 2.0 * settings.pond_warp_strength + 0.2;
        assert!(
            max_x - min_x <= maximum_width,
            "pond width exceeded warp bound"
        );
        assert!(
            max_z - min_z <= maximum_width,
            "pond length exceeded warp bound"
        );
    }

    #[test]
    fn ponds_are_sparse_across_a_400_unit_area() {
        let noise = ValueNoise2::new(17);
        let settings = WaterSettings::default().sanitized();
        let cells_per_axis = (400.0 / settings.pond_cell_size).floor() as i64;
        let mut pond_cells = 0;
        let mut total_cells = 0;

        for cell_z in 0..cells_per_axis {
            for cell_x in 0..cells_per_axis {
                let x = cell_x as f64 * settings.pond_cell_size + settings.pond_cell_size * 0.5;
                let z = cell_z as f64 * settings.pond_cell_size + settings.pond_cell_size * 0.5;
                if compute_pond_weight(x, z, &noise, &settings) > 0.0 {
                    pond_cells += 1;
                }
                total_cells += 1;
            }
        }

        let coverage = pond_cells as f64 / total_cells as f64;
        assert!(
            (0.05..=0.25).contains(&coverage),
            "pond coverage {coverage:.1}% is outside 5%-25% ({pond_cells}/{total_cells})"
        );
    }

    #[test]
    fn high_ground_ponds_reach_the_water_bed() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let x = settings.pond_cell_size * 0.5;
        let z = settings.pond_cell_size * 0.5;
        assert_eq!(compute_pond_weight(x, z, &noise, &settings), 1.0);
    }
}
