#[compute]
#version 450
#extension GL_ARB_gpu_shader_fp64 : enable

layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(binding = 2, r32f) readonly uniform image2D height_in;
layout(binding = 3, r32f) writeonly uniform image2D curvature_out;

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

double smoothstep_edge_d(double edge0, double edge1, double value) {
    if (edge0 >= edge1) {
        return value >= edge1 ? 1.0 : 0.0;
    }

    double t = clamp((value - edge0) / (edge1 - edge0), 0.0lf, 1.0lf);
    return t * t * (3.0 - 2.0 * t);
}

void main() {
    ivec2 pixel = ivec2(gl_GlobalInvocationID.xy);
    int side = int(resolution) + 1;
    int padded_side = side + 4;

    if (pixel.x < 0 || pixel.x >= side ||
        pixel.y < 0 || pixel.y >= side) {
        return;
    }

    // Output pixel (px,py) corresponds to padded texture coordinate (px+2, py+2),
    // matching the CPU padded grid where interior vertex (row,col) is at
    // padded index (row+2, col+2).
    int cx = pixel.x + 2;
    int cy = pixel.y + 2;

    float h_center = imageLoad(height_in, ivec2(cx, cy)).r;

    // Neighbors in the padded grid — no clamping needed since interior vertices
    // always have valid neighbors within the padded region.
    float h_xm1 = imageLoad(height_in, ivec2(cx - 1, cy)).r;
    float h_xp1 = imageLoad(height_in, ivec2(cx + 1, cy)).r;
    float h_zm1 = imageLoad(height_in, ivec2(cx, cy - 1)).r;
    float h_zp1 = imageLoad(height_in, ivec2(cx, cy + 1)).r;

    float h_xm2 = imageLoad(height_in, ivec2(cx - 2, cy)).r;
    float h_xp2 = imageLoad(height_in, ivec2(cx + 2, cy)).r;
    float h_zm2 = imageLoad(height_in, ivec2(cx, cy - 2)).r;
    float h_zp2 = imageLoad(height_in, ivec2(cx, cy + 2)).r;

    float laplacian =
        h_xm1 + h_xp1 + h_zm1 + h_zp1 - 4.0 * h_center;

    double next_laplacian = double(
        h_xm2 + h_xp2 + h_zm2 + h_zp2 - 4.0 * h_center
    );

    double result = (
        clamp(-double(laplacian) * 0.1lf, -0.2lf, 0.2lf) +
        clamp(-next_laplacian * 0.015lf, -0.22lf, 0.22lf)
    ) * 10.0;

    imageStore(curvature_out, pixel, vec4(float(result), 0.0, 0.0, 1.0));
}