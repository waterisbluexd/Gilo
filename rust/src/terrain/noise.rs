pub struct ValueNoise2 {
    permutation: [u8; 512],
}

impl ValueNoise2 {
    pub fn new(seed: u32) -> Self {
        let mut permutation = [0_u8; 512];
        for (index, value) in permutation.iter_mut().take(256).enumerate() {
            *value = index as u8;
        }
        let mut state = seed.wrapping_mul(7919).wrapping_add(13);
        for index in (1..256).rev() {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let swap_index = ((state as f64 / 4_294_967_296.0) * (index + 1) as f64) as usize;
            permutation.swap(index, swap_index);
        }
        for index in 0..256 {
            permutation[index + 256] = permutation[index];
        }
        Self { permutation }
    }

    fn lattice(&self, x: i64, z: i64) -> f64 {
        let x_index = x.rem_euclid(256) as usize;
        let z_index = z.rem_euclid(256) as usize;
        let index = (self.permutation[x_index] as usize + z_index) & 255;
        self.permutation[index] as f64 / 255.0
    }

    pub fn noise(&self, x: f64, z: f64) -> f64 {
        let x0 = x.floor() as i64;
        let z0 = z.floor() as i64;
        let fx = smooth_fraction(x - x0 as f64);
        let fz = smooth_fraction(z - z0 as f64);
        let top = lerp(self.lattice(x0, z0), self.lattice(x0 + 1, z0), fx);
        let bottom = lerp(self.lattice(x0, z0 + 1), self.lattice(x0 + 1, z0 + 1), fx);
        lerp(top, bottom, fz)
    }

    pub fn fbm(&self, x: f64, z: f64) -> f64 {
        let mut amplitude = 1.0;
        let mut frequency = 1.0;
        let mut value = 0.0;
        let mut weight = 0.0;
        for _ in 0..3 {
            value += self.noise(x * frequency, z * frequency) * amplitude;
            weight += amplitude;
            amplitude *= 0.45;
            frequency *= 2.0;
        }
        value / weight
    }
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

fn smooth_fraction(value: f64) -> f64 {
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
pub fn hash3(i: i64, j: i64, k: i64) -> f64 {
    let mut value = (i as u32).wrapping_mul(73_856_093)
        ^ (j as u32).wrapping_mul(19_349_663)
        ^ (k as u32).wrapping_mul(83_492_791);
    for coordinate in [i, j, k] {
        if coordinate < i32::MIN as i64 || coordinate > i32::MAX as i64 {
            value ^= ((coordinate >> 31) as u32).wrapping_mul(2_654_435_761);
        }
    }
    value = (value ^ (value >> 15)).wrapping_mul(2_246_822_519);
    ((value ^ (value >> 13)) & 4095) as f64 / 4095.0
}

#[cfg(test)]
pub fn value_noise3(x: f64, y: f64, z: f64) -> f64 {
    let i = x.floor() as i64;
    let j = y.floor() as i64;
    let k = z.floor() as i64;
    let fx = x - i as f64;
    let fy = y - j as f64;
    let fz = z - k as f64;
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let w = fz * fz * (3.0 - 2.0 * fz);

    let a = hash3(i, j, k);
    let b = hash3(i + 1, j, k);
    let c = hash3(i, j + 1, k);
    let d = hash3(i + 1, j + 1, k);
    let e = hash3(i, j, k + 1);
    let f = hash3(i + 1, j, k + 1);
    let g = hash3(i, j + 1, k + 1);
    let h = hash3(i + 1, j + 1, k + 1);

    let x1 = a + (b - a) * u;
    let x2 = c + (d - c) * u;
    let x3 = e + (f - e) * u;
    let x4 = g + (h - g) * u;
    let y1 = x1 + (x2 - x1) * v;
    let y2 = x3 + (x4 - x3) * v;
    y1 + (y2 - y1) * w
}

#[cfg(test)]
pub fn fbm3(x: f64, y: f64, z: f64) -> f64 {
    value_noise3(x, y, z) * 0.65 + value_noise3(x * 2.1, y * 2.1, z * 2.1) * 0.35
}

#[cfg(test)]
mod tests {
    use super::{fbm3, hash3, value_noise3};

    #[test]
    fn seeded_noise_is_deterministic_and_bounded() {
        let first = fbm3(-1.25, 0.75, 4.5);
        assert_eq!(first, fbm3(-1.25, 0.75, 4.5));
        assert!((0.0..=1.0).contains(&hash3(-2, 4, 9)));
        assert!((0.0..=1.0).contains(&value_noise3(-1.25, 0.75, 4.5)));
    }

    #[test]
    fn lattice_noise_supports_large_world_coordinates() {
        let first = value_noise3(3_000_000_000.25, 4.5, -6.75);
        let next_cell = value_noise3(3_000_000_001.25, 4.5, -6.75);
        assert_ne!(first, next_cell);
    }

    #[test]
    fn ordinary_coordinates_keep_the_original_hash_values() {
        fn original_hash3(i: i32, j: i32, k: i32) -> f64 {
            let mut value = (i as u32).wrapping_mul(73_856_093)
                ^ (j as u32).wrapping_mul(19_349_663)
                ^ (k as u32).wrapping_mul(83_492_791);
            value = (value ^ (value >> 15)).wrapping_mul(2_246_822_519);
            ((value ^ (value >> 13)) & 4095) as f64 / 4095.0
        }

        assert_eq!(hash3(-2, 4, 9), original_hash3(-2, 4, 9));
        assert_eq!(hash3(i32::MIN as i64, 0, 0), original_hash3(i32::MIN, 0, 0));
        assert_eq!(hash3(i32::MAX as i64, 0, 0), original_hash3(i32::MAX, 0, 0));
    }
}
