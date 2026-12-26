#[compute]
#version 450

// terrain_height.glsl
// GPU height generation compute shader for Gilo terrain.
// Ported from Rust terrain generation (generation/mod.rs, sampler.rs,
// biome generators, water/pond_carving.rs).
//
// 8x8 workgroups. Each invocation computes one vertex height.

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

// ---- Storage buffer: ValueNoise2 permutation table (512 u8 entries) ----
layout(std430, binding = 0) readonly buffer PermutationTable {
    uint permutation[512]; // stored as uint, values 0..=255
};

// ---- Uniform buffer: terrain settings (std430) ----
layout(std140, binding = 1) uniform TerrainSettings {
    uint seed;
    float chunk_size;
    uint resolution;        // side - 1
    float spacing;          // chunk_size / resolution
    float origin_x;
    float origin_z;
    float base_elevation;
    float base_elevation_variation;
    float base_noise_scale;
    float water_level;
    float pond_enabled;
    float pond_warp_strength;
    float pond_warp_scale;
    float pond_depth;
    float pond_cell_size;
    float pond_radius;
    float pond_center_jitter;
    float pond_density;
    int biome_count;
    // Per-biome settings (up to 4 biomes).
    // biome_i_threshold_min, threshold_max, blend_width, height_influence
    float biome_threshold_min[4];
    float biome_threshold_max[4];
    float biome_blend_width[4];
    float biome_height_influence[4];
    // biome_i_profile: 0=FlatMeadow, 1=RollingHills
    int biome_profile[4];
    // FlatMeadow settings
    float fm_base_height;
    float fm_broad_variation_strength;
    float fm_medium_variation_strength;
    float fm_fine_variation_strength;
    float fm_plateau_influence;
    float fm_plateau_softness;
    float fm_terrain_height_scale;
    float fm_noise_scale;
    float fm_golden_coverage;
    // RollingHills settings
    float rh_base_height;
    float rh_base_width;
    float rh_hill_height;
    float rh_hill_frequency;
    float rh_smoothness;
    float rh_fine_variation_strength;
    float rh_terrain_height_scale;
    float rh_noise_scale;
};

// ---- Output: height texture (R32F) ----
layout(binding = 2, r32f) writeonly uniform image2D height_out;

// ---- Output: curvature texture (R32F) ----
layout(binding = 3, r32f) writeonly uniform image2D curvature_out;

// ---- Output: shadow texture (R32F) ----
layout(binding = 4, r32f) writeonly uniform image2D shadow_out;

// ---- Utility: smoothstep ----
float smoothstep_edge(float edge0, float edge1, float value) {
    if (edge0 >= edge1) {
        return value >= edge1 ? 1.0 : 0.0;
    }
    float t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// ---- Utility: smooth fraction (cubic easing) ----
float smooth_fraction(float value) {
    return value * value * (3.0 - 2.0 * value);
}

// ---- Utility: lerp ----
float lerp_f(float start, float end, float weight) {
    return start + (end - start) * weight;
}

// ---- salted_hash (ports Rust salted_hash in pond_placement.rs) ----
// x, z are cell coordinates (int), salt distinguishes uses.
// Returns 0..=1.
float salted_hash(int x, int z, uint salt) {
    uint value =
        uint(x) * 73856093u ^ uint(z) * 19349663u ^ salt;
    value = (value ^ (value >> 15u)) * 2246822519u;
    float v = float((value ^ (value >> 13u)) & 4095u) / 4095.0;
    return v;
}

// ---- ValueNoise2 lattice ----
// x, z are integer lattice coordinates.
// Returns 0..=1.
float lattice_noise(int x, int z) {
    int x_index = ((x % 256) + 256) % 256;
    int z_index = ((z % 256) + 256) % 256;
    int index = (int(permutation[uint(x_index)]) + z_index) & 255;
    return float(permutation[uint(index)]) / 255.0;
}

// ---- ValueNoise2 noise (bilinear) ----
float value_noise(float x, float z) {
    int x0 = int(floor(x));
    int z0 = int(floor(z));
    float fx = smooth_fraction(x - float(x0));
    float fz = smooth_fraction(z - float(z0));
    float top = lerp_f(lattice_noise(x0, z0), lattice_noise(x0 + 1, z0), fx);
    float bottom = lerp_f(lattice_noise(x0, z0 + 1), lattice_noise(x0 + 1, z0 + 1), fx);
    return lerp_f(top, bottom, fz);
}

// ---- ValueNoise2 fbm (3 octaves) ----
float value_noise_fbm(float x, float z) {
    float amplitude = 1.0;
    float frequency = 1.0;
    float value = 0.0;
    float weight = 0.0;
    for (int i = 0; i < 3; i++) {
        value += value_noise(x * frequency, z * frequency) * amplitude;
        weight += amplitude;
        amplitude *= 0.45;
        frequency *= 2.0;
    }
    return value / weight;
}

// ---- Biome weight (ports biome_weight in biome_blending.rs) ----
float biome_weight(
    float threshold_min,
    float threshold_max,
    float blend_width,
    float elevation
) {
    float low;
    if (threshold_min <= 0.0 || blend_width == 0.0) {
        low = elevation >= threshold_min ? 1.0 : 0.0;
    } else {
        low = smoothstep_edge(threshold_min - blend_width, threshold_min + blend_width, elevation);
    }
    float high;
    if (threshold_max >= 1.0 || blend_width == 0.0) {
        high = elevation <= threshold_max ? 1.0 : 0.0;
    } else {
        high = 1.0 - smoothstep_edge(threshold_max - blend_width, threshold_max + blend_width, elevation);
    }
    return low * high;
}

// ---- integer_hash (ports biome generators' integer_hash) ----
// x, z are cell coordinates (int). Returns 0..=1.
float integer_hash(int x, int z, uint seed) {
    uint value =
        uint(x) * 374761393u +
        uint(z) * 668265263u +
        (seed * 131u);
    value = (value ^ (value >> 13u)) * 1274126177u;
    value = (value ^ (value >> 16u));
    return float(value) / 4294967296.0;
}

float flat_meadow_detail(float x, float z, uint seed,
                         float medium_strength, float fine_strength);

// ---- FlatMeadow height ----
float flat_meadow_height(float world_x, float world_z, uint seed, float base_height,
                         float broad_strength, float medium_strength, float fine_strength,
                         float plateau_influence, float plateau_softness,
                         float terrain_height_scale) {
    const float WORLD_SCALE = 10.0;
    float x = world_x * WORLD_SCALE;
    float z = world_z * WORLD_SCALE;

    float terrain_height =
        (value_noise_fbm(x * 0.006 + 3.0, z * 0.006 + 8.0) - 0.5) * 2.0 * broad_strength
        + flat_meadow_detail(x, z, seed, medium_strength, fine_strength)
        + (base_height - 5.0);

    float step_height = 1.5;
    float step_position = terrain_height / step_height;
    float lower_step = floor(step_position);
    float transition_start = (1.0 - plateau_softness) * 0.5;
    float transition_end = (1.0 + plateau_softness) * 0.5;
    float stepped_height =
        (lower_step + smoothstep_edge(transition_start, transition_end, step_position - lower_step))
        * step_height;
    return lerp_f(terrain_height, stepped_height, plateau_influence) * terrain_height_scale;
}

float flat_meadow_detail(float x, float z, uint seed,
                         float medium_strength, float fine_strength) {
    // Seed is unused in Rust detail_variation (it uses self.noise which is seeded at construction).
    // The GLSL version uses the same noise calls; seed is accepted for API symmetry.
    return (value_noise(x * 0.035 + 11.0, z * 0.035) - 0.5) * 2.0 * medium_strength
    + (value_noise(x * 0.09, z * 0.09 + 3.0) - 0.5) * 2.0 * fine_strength;
}

// ---- RollingHills height ----
float rolling_hills_height(float world_x, float world_z, uint seed,
                           float base_height, float base_width,
                           float hill_height, float hill_frequency,
                           float smoothness, float fine_strength,
                           float terrain_height_scale) {
    const float WORLD_SCALE = 10.0;
    float x = world_x * WORLD_SCALE;
    float z = world_z * WORLD_SCALE;

    float effective_frequency = hill_frequency / base_width;
    float broad = value_noise_fbm(x * effective_frequency, z * effective_frequency);
    float broad_smooth = value_noise_fbm(x * effective_frequency * 0.5, z * effective_frequency * 0.5);
    float blended_broad = lerp_f(broad, broad_smooth, smoothness);

    float fine = (value_noise(x * 0.02 + 11.0, z * 0.02 + 7.0) - 0.5) * 2.0 * fine_strength;

    float hill_height_val = blended_broad * hill_height * 2.0 - hill_height;
    float height = base_height + hill_height_val + fine;
    return height * terrain_height_scale;
}

// ---- compute_pond_weight (ports pond_placement.rs) ----
// Returns pond weight 0..=1 at world_x, world_z.
float compute_pond_weight(float world_x, float world_z,
                          float pond_cell_size, float pond_radius,
                          float pond_warp_strength, float pond_warp_scale,
                          float pond_center_jitter, float pond_density) {
    float max_radius = pond_cell_size * pond_radius;
    float max_half_jitter = max(pond_cell_size * 1.5 - max_radius, 0.0);
    float half_jitter = min(pond_cell_size * 0.5 * pond_center_jitter, max_half_jitter);
    if (max_radius <= 0.0 || pond_density <= 0.0) {
        return 0.0;
    }

    int cell_x = int(floor(world_x / pond_cell_size));
    int cell_z = int(floor(world_z / pond_cell_size));

    float warped_x = world_x
        + (value_noise(world_x * pond_warp_scale + 11.0, world_z * pond_warp_scale + 5.0) - 0.5) * 2.0 * pond_warp_strength;
    float warped_z = world_z
        + (value_noise(world_x * pond_warp_scale + 31.0, world_z * pond_warp_scale + 47.0) - 0.5) * 2.0 * pond_warp_strength;

    float cell_weight = 0.0;
    for (int dz = -1; dz <= 1; dz++) {
        for (int dx = -1; dx <= 1; dx++) {
            int cx = cell_x + dx;
            int cz = cell_z + dz;
            if (salted_hash(cx, cz, 0u) >= pond_density) {
                continue;
            }
            float jx = salted_hash(cx, cz, 1u) * 2.0 - 1.0;
            float jz = salted_hash(cx, cz, 2u) * 2.0 - 1.0;
            float radius = max_radius * (0.6 + 0.4 * salted_hash(cx, cz, 3u));
            float nx = float(cx) * pond_cell_size + pond_cell_size * 0.5 + jx * half_jitter;
            float nz = float(cz) * pond_cell_size + pond_cell_size * 0.5 + jz * half_jitter;
            float dist = sqrt((warped_x - nx) * (warped_x - nx) + (warped_z - nz) * (warped_z - nz));
            if (dist <= radius) {
                cell_weight = max(cell_weight, 1.0 - dist / radius);
            }
        }
    }
    return cell_weight;
}

// ---- smooth_weight ----
float smooth_weight(float weight) {
    return weight * weight * (3.0 - 2.0 * weight);
}

// ---- apply_water_height ----
float apply_water_height(float terrain_height, float world_x, float world_z,
                         float pond_cell_size, float pond_radius,
                         float pond_warp_strength, float pond_warp_scale,
                         float pond_center_jitter, float pond_density,
                         float water_level, float pond_depth,
                         float pond_enabled) {
    if (pond_enabled <= 0.0) {
        return terrain_height;
    }
    float cell_weight = compute_pond_weight(world_x, world_z,
        pond_cell_size, pond_radius,
        pond_warp_strength, pond_warp_scale,
        pond_center_jitter, pond_density);
    if (cell_weight <= 0.0) {
        return terrain_height;
    }
    float pond_weight = smooth_weight(cell_weight);
    float bed = water_level - pond_depth;
    return lerp_f(terrain_height, min(terrain_height, bed), pond_weight);
}

void main() {
    // Match Rust ValueNoise2::new behavior: seed 0 becomes 1.
    uint effective_seed = (seed == 0u) ? 1u : seed;

    ivec2 pixel = ivec2(gl_GlobalInvocationID.xy);
    int side = int(resolution) + 1;

    // Skip if outside the grid.
    if (pixel.x < 0 || pixel.x >= side || pixel.y < 0 || pixel.y >= side) {
        return;
    }

    // World coordinates: origin = chunk * size - size/2
    float world_x = origin_x + float(pixel.x) * spacing;
    float world_z = origin_z + float(pixel.y) * spacing;

    // ---- Sample elevation (base noise) ----
    float elevation = value_noise_fbm(world_x * base_noise_scale, world_z * base_noise_scale);

    // ---- Biome weights ----
    float weights[4];
    float total = 0.0;
    for (int i = 0; i < 4; i++) {
        if (i >= biome_count) {
            weights[i] = 0.0;
            continue;
        }
        float w = biome_weight(
            biome_threshold_min[i],
            biome_threshold_max[i],
            biome_blend_width[i],
            elevation
        );
        weights[i] = w;
        total += w;
    }
    if (total > 1.0) {
        for (int i = 0; i < 4; i++) {
            weights[i] /= total;
        }
    }

    // ---- Base height ----
    float base_height =
        base_elevation + (elevation - 0.5) * base_elevation_variation;

    // ---- Biome contribution ----
    float biome_contribution = 0.0;
    for (int i = 0; i < 4; i++) {
        if (i >= biome_count || weights[i] <= 0.0) {
            continue;
        }
        float h = 0.0;
        if (biome_profile[i] == 0) {
            // FlatMeadow
            h = flat_meadow_height(world_x, world_z, effective_seed,
                fm_base_height, fm_broad_variation_strength,
                fm_medium_variation_strength, fm_fine_variation_strength,
                fm_plateau_influence, fm_plateau_softness,
                fm_terrain_height_scale);
        } else if (biome_profile[i] == 1) {
            // RollingHills
            h = rolling_hills_height(world_x, world_z, effective_seed,
                rh_base_height, rh_base_width,
                rh_hill_height, rh_hill_frequency,
                rh_smoothness, rh_fine_variation_strength,
                rh_terrain_height_scale);
        }
        biome_contribution += h * weights[i] * biome_height_influence[i];
    }

    float height = base_height + biome_contribution;

    // ---- Pond carving ----
    height = apply_water_height(height, world_x, world_z,
        pond_cell_size, pond_radius,
        pond_warp_strength, pond_warp_scale,
        pond_center_jitter, pond_density,
        water_level, pond_depth,
        pond_enabled);

    // Write height.
    imageStore(height_out, pixel, vec4(height, 0.0, 0.0, 1.0));

    // Curvature: placeholder (Step 4 will fill this in).
    imageStore(curvature_out, pixel, vec4(0.0));

    // Shadow: placeholder (CPU shadows for now).
    imageStore(shadow_out, pixel, vec4(0.0));
}
