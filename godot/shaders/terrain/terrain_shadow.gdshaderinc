#ifndef TERRAIN_SHADOW_INCLUDE
#define TERRAIN_SHADOW_INCLUDE

#include "res://shaders/terrain/pixel_common.gdshaderinc"

uniform float shadow_scale;
uniform vec2 shadow_origin;
uniform sampler2D shadow_map : filter_nearest;

float sample_shadow(vec2 world_xz) {
    // Convert world coordinates to texture coordinates
    vec2 tc = (world_xz - shadow_origin) / (shadow_scale * 64.0);
    tc = fract(tc); // Wrap for tiling

    vec4 shadow_tex = texture(shadow_map, tc);
    return shadow_tex.r;
}

#endif
