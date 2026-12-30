#include "res://shaders/pixel_common.gdshaderinc"
// Slope/noise shading computation
// Declares its own uniforms; takes world_pos, world_normal, terrain_data,
// terrain_appearance, sun_dir as args

uniform float edge_light : hint_range(0.0, 1.0, 0.01) = 0.35;
uniform float shade_amount : hint_range(0.0, 1.0, 0.01) = 0.3;
uniform float dither_influence : hint_range(0.0, 0.5, 0.01) = 0.18;
uniform float relief_strength : hint_range(0.0, 1.0, 0.01) = 0.3;

// Stylized sunlight tint controls
uniform vec3 shade_tint = vec3(0.68, 0.76, 0.82);
uniform vec3 lit_tint = vec3(1.08, 1.05, 0.95);
uniform float shade_threshold : hint_range(0.0, 1.0, 0.01) = 0.15;
uniform float lit_threshold : hint_range(0.0, 1.0, 0.01) = 0.15;

float shade_base(vec3 world_pos, vec3 world_normal, vec4 terrain_data,
                 vec4 terrain_appearance, vec3 sun_dir) {
    vec3 n = normalize(world_normal);
    float diffuse = max(dot(n, sun_dir), 0.0);

    float shade = 0.50 + (diffuse - sun_dir.y) * 1.4 + (n.y - 1.0) * 0.25;
    shade += edge_light * terrain_data.a;
    shade += (terrain_data.r - 0.5) * 0.16;
    shade += (vn(world_pos * 7.5 + seed_off) - 0.5) * 0.07 * fd(7.5);
    shade += (vn(world_pos * 20.0 + seed_off.yzx) - 0.5) * 0.04 * fd(20.0);

    return 0.5 + (shade - 0.5) * relief_strength;
}

vec3 shade_modulate(vec3 patch_color, float shade, float sa) {
    return mix(patch_color, patch_color * (1.0 - shade * sa * 0.25), sa * 0.15);
}

float shade_multiplier(float shade, float bay, float dither_amount) {
    float level = clamp(
        floor(clamp(shade, 0.0, 1.0) * 4.0 + (bay - 0.5) * dither_amount + 0.5),
        0.0, 4.0
    );
    return (level <= 2.0) ? mix(0.84, 1.00, level / 2.0) : mix(1.00, 1.08, (level - 2.0) / 2.0);
}
