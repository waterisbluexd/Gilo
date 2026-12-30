
#ifndef SHADE_INCLUDE
#define SHADE_INCLUDE

#include "res://shaders/pixel_common.gdshaderinc"

uniform float shade_amount : hint_range(0.0, 1.0, 0.01) = 0.15;
uniform float dither_influence : hint_range(0.0, 0.5, 0.01) = 0.08;
uniform float relief_strength : hint_range(0.0, 1.0, 0.01) = 0.25;

// Purely artistic shade computation — no directional lighting.
// Returns a value in [0, 1] representing terrain shading from relief,
// noise, and surface variation.
float shade_base(vec3 world_pos, vec3 world_normal, vec4 terrain_data,
                 vec4 terrain_appearance) {
    float shade = 0.50;

    // Preserve broad and fine artistic terrain variation (noise only, no slope darkening).
    shade += (vn(world_pos * 7.5 + seed_off) - 0.5) * 0.05 * fd(7.5);

    shade += (vn(world_pos * 20.0 + seed_off.yzx) - 0.5)
        * 0.03 * fd(20.0);

    return 0.5 + (shade - 0.5) * relief_strength;
}

vec3 shade_modulate(
    vec3 patch_color,
    float shade,
    float sa
) {
    return mix(
        patch_color,
        patch_color * (1.0 - shade * sa * 0.25),
        sa * 0.15
    );
}

float shade_multiplier(
    float shade,
    float bay,
    float dither_amount
) {
    float level = clamp(
        floor(
            clamp(shade, 0.0, 1.0) * 4.0
            + (bay - 0.5) * dither_amount
            + 0.5
        ),
        0.0,
        4.0
    );

    return (level <= 2.0)
        ? mix(0.84, 1.00, level / 2.0)
        : mix(1.00, 1.08, (level - 2.0) / 2.0);
}

#endif
