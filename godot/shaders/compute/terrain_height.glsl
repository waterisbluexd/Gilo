#[compute]
#version 450
#extension GL_ARB_gpu_shader_fp64 : enable

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(std430, binding = 0) readonly buffer PermutationTable {
    uint permutation[512];
};

layout(std140, binding = 1) uniform TerrainSettings {
    uint seed;
    float chunk_size;
    uint resolution;
    float spacing;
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
    float biome_threshold_min[4];
    float biome_threshold_max[4];
    float biome_blend_width[4];
    float biome_height_influence[4];
    int biome_profile[4];
    float fm_base_height;
    float fm_broad_variation_strength;
    float fm_medium_variation_strength;
    float fm_fine_variation_strength;
    float fm_plateau_influence;
    float fm_plateau_softness;
    float fm_terrain_height_scale;
    float fm_noise_scale;
    float fm_golden_coverage;
    float rh_base_height;
    float rh_base_width;
    float rh_hill_height;
    float rh_hill_frequency;
    float rh_effective_frequency;
    float rh_smoothness;
    float rh_fine_variation_strength;
    float rh_terrain_height_scale;
    float rh_noise_scale;
};

layout(binding = 2, r32f) uniform image2D height_out;
layout(binding = 3, r32f) writeonly uniform image2D curvature_out;
layout(binding = 4, r32f) writeonly uniform image2D shadow_out;

float smoothstep_edge(float edge0, float edge1, float value) {
    if (edge0 >= edge1) {
        return value >= edge1 ? 1.0 : 0.0;
    }
    float t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

float lerp_f(float start, float end, float weight) {
    return start + (end - start) * weight;
}

double smoothstep_edge_d(double edge0, double edge1, double value) {
    if (edge0 >= edge1) {
        return value >= edge1 ? 1.0 : 0.0;
    }
    double t = clamp((value - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

double smooth_fraction_d(double value) {
    return value * value * (3.0 - 2.0 * value);
}

double lerp_d(double start, double end, double weight) {
    return start + (end - start) * weight;
}

float salted_hash(int x, int z, uint salt) {
    uint value = uint(x) * 73856093u ^ uint(z) * 19349663u ^ salt;
    value = (value ^ (value >> 15u)) * 2246822519u;
    return float((value ^ (value >> 13u)) & 4095u) / 4095.0;
}

double lattice_noise_d(int x, int z) {
    int x_index = ((x % 256) + 256) % 256;
    int z_index = ((z % 256) + 256) % 256;
    int index = (int(permutation[uint(x_index)]) + z_index) & 255;
    return double(permutation[uint(index)]) / 255.0;
}

double value_noise_d(double x, double z) {
    int x0 = int(floor(x));
    int z0 = int(floor(z));
    double fx = smooth_fraction_d(x - double(x0));
    double fz = smooth_fraction_d(z - double(z0));
    double top = lerp_d(lattice_noise_d(x0, z0), lattice_noise_d(x0 + 1, z0), fx);
    double bottom = lerp_d(lattice_noise_d(x0, z0 + 1), lattice_noise_d(x0 + 1, z0 + 1), fx);
    return lerp_d(top, bottom, fz);
}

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

float biome_weight(float threshold_min, float threshold_max, float blend_width, float elevation) {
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

double flat_meadow_detail(double x, double z, float medium_strength, float fine_strength) {
    return (value_noise_d(x * 0.035 + 11.0, z * 0.035) - 0.5) * 2.0 * double(medium_strength)
        + (value_noise_d(x * 0.09, z * 0.09 + 3.0) - 0.5) * 2.0 * double(fine_strength);
}

float flat_meadow_height(double world_x, double world_z, float base_height,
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

float rolling_hills_height(double world_x, double world_z,
                           float base_height, float hill_height,
                           float effective_frequency,
                           float smoothness, float fine_strength,
                           float terrain_height_scale) {
    // CPU: x = world_x * WORLD_SCALE (10.0), then noise(x * effective_frequency)
    // => world_x * 10.0 * effective_frequency
    double x = world_x * 10.0 * double(effective_frequency);
    double z = world_z * 10.0 * double(effective_frequency);

    double broad = value_noise_fbm_d(x, z);
    double broad_smooth = value_noise_fbm_d(x * 0.5, z * 0.5);
    double blended_broad = lerp_d(broad, broad_smooth, double(smoothness));

    double fine = (value_noise_d(world_x * 0.2 + 11.0, world_z * 0.2 + 7.0) - 0.5) * 2.0 * double(fine_strength);

    double hill = blended_broad * double(hill_height) * 2.0 - double(hill_height);
    return float((double(base_height) + hill + fine) * double(terrain_height_scale));
}

float compute_pond_weight(double world_x, double world_z) {
    double cell_size = double(pond_cell_size);
    double warp_strength = double(pond_warp_strength);
    double warp_scale = double(pond_warp_scale);
    double density = double(pond_density);

    double max_radius = cell_size * double(pond_radius);
    double max_half_jitter = max(cell_size * 1.5 - max_radius, 0.0);
    double half_jitter = min(cell_size * 0.5 * double(pond_center_jitter), max_half_jitter);
    if (max_radius <= 0.0 || density <= 0.0) {
        return 0.0;
    }

    int cell_x = int(floor(world_x / cell_size));
    int cell_z = int(floor(world_z / cell_size));

    double warped_x = world_x
        + (value_noise_d(world_x * warp_scale + 11.0, world_z * warp_scale + 5.0) - 0.5) * 2.0 * warp_strength;
    double warped_z = world_z
        + (value_noise_d(world_x * warp_scale + 31.0, world_z * warp_scale + 47.0) - 0.5) * 2.0 * warp_strength;

    double cell_weight = 0.0;
    for (int dz = -1; dz <= 1; dz++) {
        for (int dx = -1; dx <= 1; dx++) {
            int cx = cell_x + dx;
            int cz = cell_z + dz;
            if (salted_hash(cx, cz, 0u) >= density) {
                continue;
            }
            double jx = salted_hash(cx, cz, 1u) * 2.0 - 1.0;
            double jz = salted_hash(cx, cz, 2u) * 2.0 - 1.0;
            double r = max_radius * (0.6 + 0.4 * salted_hash(cx, cz, 3u));
            double nx = double(cx) * cell_size + cell_size * 0.5 + jx * half_jitter;
            double nz = double(cz) * cell_size + cell_size * 0.5 + jz * half_jitter;
            double dist = sqrt((warped_x - nx) * (warped_x - nx) + (warped_z - nz) * (warped_z - nz));
            if (dist <= r) {
                cell_weight = max(cell_weight, 1.0 - dist / r);
            }
        }
    }
    return float(cell_weight);
}

float apply_water_height(float terrain_height, double world_x, double world_z) {
    if (pond_enabled <= 0.0) {
        return terrain_height;
    }
    float cell_weight = compute_pond_weight(world_x, world_z);
    if (cell_weight <= 0.0) {
        return terrain_height;
    }
    float pond_weight = cell_weight * cell_weight * (3.0 - 2.0 * cell_weight);
    float bed = water_level - pond_depth;
    return lerp_f(terrain_height, min(terrain_height, bed), pond_weight);
}

void main() {
    ivec2 pixel = ivec2(gl_GlobalInvocationID.xy);
    int side = int(resolution) + 1;
    int padded_side = side + 4;

    // Padded grid: pixel (0,0) maps to world origin - 2*spacing on each side,
    // matching the CPU padded grid in generation/height.rs.
    if (pixel.x >= padded_side || pixel.y >= padded_side) {
        return;
    }

    // World coordinates with 2-sample padding margin, matching CPU:
    //   world_x = origin_x + (pixel.x - 2.0) * spacing
    double world_x = double(origin_x) + (double(pixel.x) - 2.0) * double(spacing);
    double world_z = double(origin_z) + (double(pixel.y) - 2.0) * double(spacing);

    double elevation = value_noise_fbm_d(world_x * double(base_noise_scale), world_z * double(base_noise_scale));

    float weights[4];
    float total = 0.0;
    for (int i = 0; i < 4; i++) {
        if (i >= biome_count) {
            weights[i] = 0.0;
            continue;
        }
        float w = biome_weight(biome_threshold_min[i], biome_threshold_max[i],
                               biome_blend_width[i], float(elevation));
        weights[i] = w;
        total += w;
    }
    if (total > 1.0) {
        for (int i = 0; i < 4; i++) {
            weights[i] /= total;
        }
    }

    double base_height = double(base_elevation) + (elevation - 0.5) * double(base_elevation_variation);

    double biome_contribution = 0.0;
    for (int i = 0; i < 4; i++) {
        if (i >= biome_count || weights[i] <= 0.0) {
            continue;
        }
        double h = 0.0;
        if (biome_profile[i] == 0) {
            h = double(flat_meadow_height(world_x, world_z,
                fm_base_height, fm_broad_variation_strength,
                fm_medium_variation_strength, fm_fine_variation_strength,
                fm_plateau_influence, fm_plateau_softness,
                fm_terrain_height_scale));
        } else if (biome_profile[i] == 1) {
            h = double(rolling_hills_height(world_x, world_z,
                rh_base_height, rh_hill_height, rh_effective_frequency,
                rh_smoothness, rh_fine_variation_strength,
                rh_terrain_height_scale));
        }
        biome_contribution += h * double(weights[i]) * double(biome_height_influence[i]);
    }

    float height = apply_water_height(float(base_height + biome_contribution), world_x, world_z);

    imageStore(height_out, pixel, vec4(height, 0.0, 0.0, 1.0));
    imageStore(curvature_out, pixel, vec4(0.0));
    imageStore(shadow_out, pixel, vec4(0.0));
}