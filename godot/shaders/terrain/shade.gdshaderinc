#ifndef SHADE_INCLUDE
#define SHADE_INCLUDE

#include "res://shaders/terrain/pixel_common.gdshaderinc"

uniform float shade_amount : hint_range(0.0, 1.0, 0.01) = 0.15;
uniform float dither_influence : hint_range(0.0, 0.5, 0.01) = 0.0;
uniform float relief_strength : hint_range(0.0, 1.0, 0.01) = 0.25;

// Subtle surface variation only.
// No slope, elevation, normal or curvature shading.
float shade_base(
    vec3 world_pos,
    vec3 world_normal,
    vec4 terrain_data,
    vec4 terrain_appearance
) {
    float variation = 0.0;

    variation += (vn(world_pos * 7.5 + seed_off) - 0.5)
        * 0.05 * fd(7.5);

    variation += (vn(world_pos * 20.0 + seed_off.yzx) - 0.5)
        * 0.03 * fd(20.0);

    return 0.5 + variation * relief_strength;
}

// Apply gentle, continuous surface variation.
vec3 shade_modulate(
    vec3 patch_color,
    float shade,
    float sa
) {
    float variation = (shade - 0.5) * sa;

    return patch_color * (1.0 + variation);
}

// No additional brightness bands or Bayer dithering.
float shade_multiplier(
    float shade,
    float bay,
    float dither_amount
) {
    return 1.0;
}

#endif