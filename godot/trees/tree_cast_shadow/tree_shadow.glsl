#[compute]
#version 450
layout(local_size_x = 8, local_size_y = 8, local_size_z = 1) in;

layout(std430, binding = 0) readonly buffer TreeBuffer {
    float tree_data[];
};

layout(std140, binding = 1) uniform ShadowSettings {
    vec2 origin;           // world origin (x, z)
    float spacing;         // world spacing per pixel
    float shadow_side;     // shadow texture resolution
    float sun_elevation;   // sun elevation angle (0..1)
    vec3 sun_dir;          // sun direction
    float shadow_strength; // shadow intensity multiplier
    float max_shadow_len;  // maximum shadow length
    float shadow_length_scale; // length scale factor
    float pad;             // padding
};

layout(binding = 2, r32f) writeonly uniform image2D shadow_out;

void main() {
    ivec2 pixel = ivec2(gl_GlobalInvocationID.xy);
    if (pixel.x >= int(shadow_side) || pixel.y >= int(shadow_side)) {
        return;
    }

    // Compute world coordinates for this pixel
    float world_x = origin.x + float(pixel.x) * spacing;
    float world_z = origin.y + float(pixel.y) * spacing;

    float shadow_val = 0.0;

    // Iterate over all trees
    int num_trees = int(tree_data.length() / 6.0);
    for (int i = 0; i < num_trees; i++) {
        int base = i * 6;
        vec3 t_pos = vec3(
            tree_data[base + 0],
            tree_data[base + 1],
            tree_data[base + 2]
        );
        float tree_type = tree_data[base + 3];
        float t_scale = tree_data[base + 4];
        float canopy_width = tree_data[base + 5];

        // Skip if too far from this pixel
        float dx = world_x - t_pos.x;
        float dz = world_z - t_pos.z;
        float dist_sq = dx * dx + dz * dz;
        float max_reach = canopy_width * 1.5 + max_shadow_len;
        if (dist_sq > max_reach * max_reach) {
            continue;
        }

        // Project canopy along shadow direction (away from sun)
        vec2 sun_xz = normalize(vec2(sun_dir.x, sun_dir.z));
        float shadow_len = canopy_width * sun_elevation * shadow_length_scale;
        shadow_len = clamp(shadow_len, 0.0, max_shadow_len);

        vec2 shadow_center = vec2(t_pos.x, t_pos.z) - sun_xz * shadow_len * 0.5;

        float sx = world_x - shadow_center.x;
        float sz = world_z - shadow_center.y;

        // Elliptical shadow shape elongated along shadow direction
        float shadow_radius = canopy_width * 0.5;
        float shadow_len_ellipse = shadow_len * 0.5 + canopy_width * 0.5;

        float a = shadow_len_ellipse;
        float b = shadow_radius;

        float ca = sun_xz.x;
        float sa = sun_xz.y;
        float rx = sx * ca + sz * sa;
        float rz = -sx * sa + sz * ca;

        float ellipse_val = (rx * rx) / (a * a + 0.001) + (rz * rz) / (b * b + 0.001);

        if (ellipse_val <= 1.0) {
            float d = sqrt(ellipse_val);
            float intensity = 1.0 - d;
            intensity = clamp(intensity, 0.0, 1.0);
            float edge = smoothstep(0.8, 1.0, d);
            intensity = intensity * (1.0 - edge * 0.5);
            shadow_val = max(shadow_val, intensity * shadow_strength);
        }
    }

    imageWrite(shadow_out, pixel, vec4(shadow_val, 0.0, 0.0, 1.0));
}