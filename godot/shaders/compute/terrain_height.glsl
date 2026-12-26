#[compute]
#version 450
#extension GL_ARB_gpu_shader_fp64 : enable

// terrain_height.glsl
// GPU height generation compute shader for Gilo terrain.
// Ported from Rust terrain generation (generation/mod.rs, sampler.rs,
// biome generators, water/pond_carving.rs).
//
// 8x8 workgroups. Each invocation computes one vertex height.
//
// NOTE: All noise computations use double precision (matching CPU f64)
// to avoid precision loss at large world coordinates. Desktop GPUs
// (RTX 3050+) support GL_ARB_gpu_shader_fp64.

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
    float rh_effective_frequency; // hill_frequency / base_width (shader multiplies by WORLD_SCALE)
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

// ---- Utility: smoothstep (float) ----
float smoothstep_edge(float edge0, float edge1, float value) {
    if (edge0 >= edge1) {
        return value >= edge1 ? 1.0 : 0.0;
    }
    float t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// ---- Utility: smooth fraction (float) ----
float smooth_fraction(float value) {
    return value * value * (3.0 - 2.0 * value);
}

// ---- Utility: lerp (float) ----
float lerp_f(float start, float end, float weight) {
    return start + (end - start) * weight;
}

// ---- Utility: smoothstep (double) ----
double smoothstep_edge_d(double edge0, double edge1, double value) {
    if (edge0 >= edge1) {
        return value >= edge1 ? 1.0 : 0.0;
    }
    double t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// ---- Utility: smooth fraction (double) ----
double smooth_fraction_d(double value) {
    return value * value * (3.0 - 2.0 * value);
}

// ---- Utility: lerp (double) ----
double lerp_d(double start, double end, double weight) {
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

// ---- ValueNoise2 lattice (double) ----
// x, z are integer lattice coordinates.
// Returns 0..=1.
double lattice_noise_d(int x, int z) {
    int x_index = ((x % 256) + 256) % 256;
    int z_index = ((z % 256) + 256) % 256;
    int index = (int(permutation[uint(x_index)]) + z_index) & 255;
    return double(permutation[uint(index)]) / 255.0;
}

// ---- ValueNoise2 noise (double, bilinear) ----
double value_noise_d(double x, double z) {
    int x0 = int(floor(x));
    int z0 = int(floor(z));
    double fx = smooth_fraction_d(x - double(x0));
    double fz = smooth_fraction_d(z - double(z0));
    double top = lerp_d(lattice_noise_d(x0, z0), lattice_noise_d(x0 + 1, z0), fx);
    double bottom = lerp_d(lattice_noise_d(x0, z0 + 1), lattice_noise_d(x0 + 1, z0 + 1), fx);
    return lerp_d(top, bottom, fz);
}

// ---- ValueNoise2 fbm (double, 3 octaves) ----
double value_noise_fbm_d(double x, double z) {
    double amplitude = 1.0;
    double frequency = 1.0;
    double value = 0.0;
    double weight = 0.0;
    for (int i = 0; i < 3; i++) {
        value += value_noise_d(x * frequency, z * frequency) * amplitude;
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

// ---- flat_meadow_detail (ports Rust FlatMeadow::detail_variation) ----
// Uses double precision to match CPU f64 computation.
double flat_meadow_detail(double x, double z, float medium_strength, float fine_strength) {
    return double((value_noise_d(x * 0.035 + 11.0, z * 0.035) - 0.5) * 2.0 * double(medium_strength))
        + double((value_noise_d(x * 0.09, z * 0.09 + 3.0) - 0.5) * 2.0 * double(fine_strength));
}

// ---- FlatMeadow height (ports Rust FlatMeadow::height) ----
float flat_meadow_height(double world_x, double world_z, uint seed, float base_height,
                         float broad_strength, float medium_strength, float fine_strength,
                         float plateau_influence, float plateau_softness,
                         float terrain_height_scale) {
    const double WORLD_SCALE = 10.0;
    double x = world_x * WORLD_SCALE;
    double z = world_z * WORLD_SCALE;

    double terrain_height =
        (value_noise_fbm_d(x * 0.006 + 3.0, z * 0.006 + 8.0) - 0.5) * 2.0 * double(broad_strength)
        + flat_meadow_detail(x, z, medium_strength, fine_strength)
        + (double(base_height) - 5.0);

    double step_height = 1.5;
    double step_position = terrain_height / step_height;
    double lower_step = floor(step_position);
    double transition_start = (1.0 - double(plateau_softness)) * 0.5;
    double transition_end = (1.0 + double(plateau_softness)) * 0.5;
    double stepped_height =
        (lower_step + smoothstep_edge_d(transition_start, transition_end, step_position - lower_step))
        * step_height;
    return float(lerp_d(terrain_height, stepped_height, double(plateau_influence)) * double(terrain_height_scale));
}

// ---- RollingHills height (ports Rust RollingHills::height) ----
float rolling_hills_height(double world_x, double world_z, uint seed,
                           float base_height, float base_width,
                           float hill_height, float rh_effective_frequency,
                           float smoothness, float fine_strength,
                           float terrain_height_scale) {
    // rh_effective_frequency = WORLD_SCALE * hill_frequency / base_width (computed in f64 on Rust)
    // So world_x * rh_effective_frequency = world_x * WORLD_SCALE * hill_frequency / base_width
    // which matches Rust: x * effective_frequency where x = world_x * WORLD_SCALE
    double x = world_x * double(rh_effective_frequency);
    double z = world_z * double(rh_effective_frequency);

    double broad = value_noise_fbm_d(x, z);
    double broad_smooth = value_noise_fbm_d(x * 0.5, z * 0.5);
    double blended_broad = lerp_d(broad, broad_smooth, double(smoothness));

    // Rust: noise(x * 0.02 + 11.0, z * 0.02 + 7.0) where x = world_x * WORLD_SCALE
    // => world_x * 10.0 * 0.02 = world_x * 0.2
    double fine = (value_noise_d(world_x * 0.2 + 11.0, world_z * 0.2 + 7.0) - 0.5) * 2.0 * double(fine_strength);

    double hill_height_val = blended_broad * double(hill_height) * 2.0 - double(hill_height);
    double height = double(base_height) + hill_height_val + fine;
    return float(height * double(terrain_height_scale));
}

// ---- compute_pond_weight (ports pond_placement.rs) ----
// Returns pond weight 0..=1 at world_x, world_z.
float compute_pond_weight(double world_x, double world_z,
                          float pond_cell_size, float pond_radius,
                          float pond_warp_strength, float pond_warp_scale,
                          float pond_center_jitter, float pond_density) {
    double d_world_x = world_x;
    double d_world_z = world_z;
    double d_cell_size = double(pond_cell_size);
    double d_radius = double(pond_radius);
    double d_warp_strength = double(pond_warp_strength);
    double d_warp_scale = double(pond_warp_scale);
    double d_center_jitter = double(pond_center_jitter);
    double d_density = double(pond_density);

    double max_radius = d_cell_size * d_radius;
    double max_half_jitter = max(d_cell_size * 1.5 - max_radius, 0.0);
    double half_jitter = min(d_cell_size * 0.5 * d_center_jitter, max_half_jitter);
    if (max_radius <= 0.0 || d_density <= 0.0) {
        return 0.0;
    }

    int cell_x = int(floor(d_world_x / d_cell_size));
    int cell_z = int(floor(d_world_z / d_cell_size));

    double warped_x = d_world_x
        + (value_noise_d(d_world_x * d_warp_scale + 11.0, d_world_z * d_warp_scale + 5.0) - 0.5) * 2.0 * d_warp_strength;
    double warped_z = d_world_z
        + (value_noise_d(d_world_x * d_warp_scale + 31.0, d_world_z * d_warp_scale + 47.0) - 0.5) * 2.0 * d_warp_strength;

    double cell_weight = 0.0;
    for (int dz = -1; dz <= 1; dz++) {
        for (int dx = -1; dx <= 1; dx++) {
            int cx = cell_x + dx;
            int cz = cell_z + dz;
            if (salted_hash(cx, cz, 0u) >= d_density) {
                continue;
            }
            double jx = salted_hash(cx, cz, 1u) * 2.0 - 1.0;
            double jz = salted_hash(cx, cz, 2u) * 2.0 - 1.0;
            double r = max_radius * (0.6 + 0.4 * salted_hash(cx, cz, 3u));
            double nx = double(cx) * d_cell_size + d_cell_size * 0.5 + jx * half_jitter;
            double nz = double(cz) * d_cell_size + d_cell_size * 0.5 + jz * half_jitter;
            double dist = sqrt((warped_x - nx) * (warped_x - nx) + (warped_z - nz) * (warped_z - nz));
            if (dist <= r) {
                cell_weight = max(cell_weight, 1.0 - dist / r);
            }
        }
    }
    return float(cell_weight);
}

// ---- smooth_weight ----
float smooth_weight(float weight) {
    return weight * weight * (3.0 - 2.0 * weight);
}

// ---- apply_water_height ----
float apply_water_height(float terrain_height, double world_x, double world_z,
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

    // World coordinates computed in double to match CPU f64 exactly.
    double world_x = double(origin_x) + double(pixel.x) * double(spacing);
    double world_z = double(origin_z) + double(pixel.y) * double(spacing);

    // ---- Sample elevation (base noise) ----
    double elevation = value_noise_fbm_d(world_x * double(base_noise_scale), world_z * double(base_noise_scale));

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
            float(elevation)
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
    double base_height = double(base_elevation) + (elevation - 0.5) * double(base_elevation_variation);

    // ---- Biome contribution ----
    double biome_contribution = 0.0;
    for (int i = 0; i < 4; i++) {
        if (i >= biome_count || weights[i] <= 0.0) {
            continue;
        }
        double h = 0.0;
        if (biome_profile[i] == 0) {
            // FlatMeadow
            h = double(flat_meadow_height(world_x, world_z, effective_seed,
                fm_base_height, fm_broad_variation_strength,
                fm_medium_variation_strength, fm_fine_variation_strength,
                fm_plateau_influence, fm_plateau_softness,
                fm_terrain_height_scale));
        } else if (biome_profile[i] == 1) {
            // RollingHills
            h = double(rolling_hills_height(world_x, world_z, effective_seed,
                rh_base_height, rh_base_width,
                rh_hill_height, rh_effective_frequency,
                rh_smoothness, rh_fine_variation_strength,
                rh_terrain_height_scale));
        }
        biome_contribution += h * double(weights[i]) * double(biome_height_influence[i]);
    }

    double height = base_height + biome_contribution;

    // ---- Pond carving ----
    height = double(apply_water_height(float(height), world_x, world_z,
        pond_cell_size, pond_radius,
        pond_warp_strength, pond_warp_scale,
        pond_center_jitter, pond_density,
        water_level, pond_depth,
        pond_enabled));

    // Write height.
    imageStore(height_out, pixel, vec4(float(height), 0.0, 0.0, 1.0));

    // Curvature: placeholder (Step 4 will fill this in).
    imageStore(curvature_out, pixel, vec4(0.0));

    // Shadow: placeholder (CPU shadows for now).
    imageStore(shadow_out, pixel, vec4(0.0));
}
