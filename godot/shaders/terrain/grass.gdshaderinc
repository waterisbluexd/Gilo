#include "res://shaders/pixel_common.gdshaderinc"
// Grass/band/clump/flower patch generation
// Declares its own uniforms; takes world_pos, terrain_appearance, bay as args

uniform float seed : hint_range(0.0, 1000.0, 1.0) = 0.0;
uniform float band_scale : hint_range(0.0001, 1.0, 0.0001) = 0.001;
uniform float warp_amount : hint_range(0.0, 1.0, 0.01) = 1.0;
uniform float tone_share_0 : hint_range(0.0, 1.0, 0.001) = 0.25;
uniform float tone_share_1 : hint_range(0.0, 1.0, 0.001) = 0.37;
uniform float tone_share_2 : hint_range(0.0, 1.0, 0.001) = 0.42;
uniform float tone_share_3 : hint_range(0.0, 1.0, 0.001) = 0.61;
uniform float tone_share_4 : hint_range(0.0, 1.0, 0.001) = 0.74;
uniform float clump_count : hint_range(0.0, 1.0, 0.01) = 0.15;
uniform float clump_size : hint_range(0.01, 2.0, 0.01) = 0.4;
uniform float flower_count : hint_range(0.0, 1.0, 0.01) = 0.05;
uniform float macro_scale : hint_range(0.001, 1.0, 0.001) = 0.008;
uniform float macro_strength : hint_range(0.0, 1.0, 0.01) = 0.15;
uniform float macro_tint : hint_range(0.0, 1.0, 0.01) = 0.10;
uniform sampler2D grass_stamps : filter_nearest;
uniform float texel_size : hint_range(0.001, 5.0, 0.001) = 0.5;
uniform float row_jitter : hint_range(0.0, 1.0, 0.01) = 0.1;

uniform vec3 biome_palette[28];
uniform float biome_influence[4];

vec3 grass_color(vec3 world_pos, vec4 terrain_appearance, float bay) {
    // ---- Macro noise (regional variation: shifts coverage and hue) ----
    float macro_n = vn(vec3(world_pos.xz * macro_scale, seed));
    float coverage_shift = macro_n * macro_strength;
    float hue_shift = macro_n * macro_tint;

    // ---- Domain-warped band noise ----
    // Reference: grids 14x22 warp; 9x15, 21x34, 55x89 weighted .6/.28/.12; warp .055/.04
    vec2 p = world_pos.xz * band_scale;
    vec2 warp = vec2(
        vn(vec3(p.x * 14.0, 0.0, seed + 1.0)) * 0.055 * warp_amount,
        vn(vec3(0.0, p.y * 22.0, seed + 2.0)) * 0.04 * warp_amount
    );
    p += warp;

    float band_n = 0.0;
    band_n += vn(vec3(p.x * 9.0, p.y * 15.0, seed + 3.0)) * 0.6;
    band_n += vn(vec3(p.x * 21.0, p.y * 34.0, seed + 4.0)) * 0.28;
    band_n += vn(vec3(p.x * 55.0, p.y * 89.0, seed + 5.0)) * 0.12;
    band_n = clamp(band_n, 0.0, 1.0);

    // Apply macro coverage shift
    band_n += coverage_shift;
    band_n = clamp(band_n, 0.0, 1.0);

    // ---- Tone thresholds ----
    float t0 = tone_share_0;
    float t1 = tone_share_1;
    float t2 = tone_share_2;
    float t3 = tone_share_3;
    float t4 = tone_share_4;

    int tone;
    if (band_n < t0) {
        tone = 0;
    } else if (band_n < t1) {
        tone = 1;
    } else if (band_n < t2) {
        // Checker dither between tone 1 and tone 2 at the 20-30% boundary
        vec2 cell = floor(world_pos.xz / pixel_world);
        float bay_local = BAY[int(mod(cell.y, 4.0)) * 4 + int(mod(cell.x, 4.0))] / 16.0;
        tone = bay_local > 0.5 ? 2 : 1;
    } else if (band_n < t3) {
        tone = 3;
    } else if (band_n < t4) {
        tone = 4;
    } else {
        tone = 5;
    }

    // ---- Base color from 7-color palette ----
    vec3 pal_deep = vec3(0.427, 0.459, 0.192);
    vec3 pal_shade = vec3(0.502, 0.561, 0.200);
    vec3 pal_olive = vec3(0.565, 0.596, 0.137);
    vec3 pal_base = vec3(0.647, 0.639, 0.110);
    vec3 pal_light = vec3(0.745, 0.698, 0.188);
    vec3 pal_sun = vec3(0.827, 0.773, 0.267);
    vec3 pal_flower = vec3(0.914, 0.890, 0.690);

    vec3 default_color;
    if (tone == 0) default_color = pal_deep;
    else if (tone == 1) default_color = pal_shade;
    else if (tone == 2) default_color = pal_olive;
    else if (tone == 3) default_color = pal_base;
    else if (tone == 4) default_color = pal_light;
    else if (tone == 5) default_color = pal_sun;
    else default_color = pal_flower;

    // ---- Pick ONE biome per pixel using Bayer value vs accumulated weights ----
    float w0 = terrain_appearance.r;
    float w1 = terrain_appearance.g;
    float w2 = terrain_appearance.b;

    int biome_idx;
    if (bay < w0) {
        biome_idx = 0;
    } else if (bay < w0 + w1) {
        biome_idx = 1;
    } else if (bay < w0 + w1 + w2) {
        biome_idx = 2;
    } else {
        biome_idx = 3;
    }
    biome_idx = clamp(biome_idx, 0, 3);

    // Get biome's palette color for this tone.
    int palette_offset = biome_idx * 7;
    vec3 biome_color;
    if (tone == 0) biome_color = biome_palette[palette_offset + 0];
    else if (tone == 1) biome_color = biome_palette[palette_offset + 1];
    else if (tone == 2) biome_color = biome_palette[palette_offset + 2];
    else if (tone == 3) biome_color = biome_palette[palette_offset + 3];
    else if (tone == 4) biome_color = biome_palette[palette_offset + 4];
    else if (tone == 5) biome_color = biome_palette[palette_offset + 5];
    else biome_color = biome_palette[palette_offset + 6];

    // Mix default color with biome color based on influence.
    float influence = biome_influence[biome_idx];
    vec3 patch_color = mix(default_color, biome_color, influence);

    // Apply macro tint (slight hue shift between regions).
    int next_tone = clamp(tone + 1, 0, 6);
    vec3 default_next;
    if (next_tone == 0) default_next = pal_deep;
    else if (next_tone == 1) default_next = pal_shade;
    else if (next_tone == 2) default_next = pal_olive;
    else if (next_tone == 3) default_next = pal_base;
    else if (next_tone == 4) default_next = pal_light;
    else if (next_tone == 5) default_next = pal_sun;
    else default_next = pal_flower;

    vec3 biome_next;
    if (next_tone == 0) biome_next = biome_palette[palette_offset + 0];
    else if (next_tone == 1) biome_next = biome_palette[palette_offset + 1];
    else if (next_tone == 2) biome_next = biome_palette[palette_offset + 2];
    else if (next_tone == 3) biome_next = biome_palette[palette_offset + 3];
    else if (next_tone == 4) biome_next = biome_palette[palette_offset + 4];
    else if (next_tone == 5) biome_next = biome_palette[palette_offset + 5];
    else biome_next = biome_palette[palette_offset + 6];

    vec3 mixed_next = mix(default_next, biome_next, influence);
    patch_color = mix(patch_color, mixed_next, hue_shift * 0.15);

    // ---- Row offset: offset each screen row sideways by hashed amount ----
    float row = floor(world_pos.z / pixel_world);
    float row_off = vn(vec3(row, seed + 100.0, 0.0)) * row_jitter * pixel_world;
    vec2 offset_pos = world_pos.xz + vec2(row_off, 0.0);

    // ---- World-space grid for stamp placement ----
    vec2 cell = floor(offset_pos / texel_size);
    float cell_hash = vn(vec3(cell, seed + 200.0));

    // Clumps only near tone edges (20% and 77% boundaries)
    bool near_edge = abs(band_n - t1) < 0.02 || abs(band_n - t3) < 0.02;

    float stamp_apply = 0.0;

    if (cell_hash < clump_count && near_edge) {
        // Place clump stamp (variants 0-1, atlas x=0..31, y=0..15)
        int variant = int(mod(vn(vec3(cell, seed + 300.0)) * 4.0, 2.0));
        bool flip = vn(vec3(cell, seed + 400.0)) > 0.5;
        float local_x = mod(offset_pos.x, texel_size) / texel_size;
        float local_y = mod(offset_pos.y, texel_size) / texel_size;
        local_x += (vn(vec3(cell, seed + 500.0)) - 0.5) * 0.2;
        local_y += (vn(vec3(cell, seed + 600.0)) - 0.5) * 0.2;
        local_x = clamp(local_x, 0.0, 1.0);
        local_y = clamp(local_y, 0.0, 1.0);

        int atlas_vx = variant * 16 + int(local_x * 16.0);
        if (flip) {
            atlas_vx = (variant + 1) * 16 - 1 - int(local_x * 16.0);
        }
        atlas_vx = clamp(atlas_vx, variant * 16, variant * 16 + 15);
        int atlas_vy = clamp(int(local_y * 16.0), 0, 15);

        vec4 stamp_texel = texelFetch(grass_stamps, ivec2(atlas_vx, atlas_vy), 0);

        // Fade out at far zoom to prevent shimmer
        float texel_screen = texel_size / pixel_world;
        float fade = smoothstep(0.5, 1.0, texel_screen);

        if (stamp_texel.a > 0.5 && fade > 0.0) {
            float brightness = dot(stamp_texel.rgb, vec3(0.299, 0.587, 0.114));
            stamp_apply = (brightness - 0.5) * 2.0 * clump_size * fade;
        }
    } else if (cell_hash < clump_count + flower_count) {
        // Place flower stamp (variants 0-3, atlas x=0..31, y=16..23)
        int variant = int(mod(vn(vec3(cell, seed + 700.0)) * 4.0, 4.0));
        bool flip = vn(vec3(cell, seed + 800.0)) > 0.5;
        float local_x = mod(offset_pos.x, texel_size) / texel_size;
        float local_y = mod(offset_pos.y, texel_size) / texel_size;

        int atlas_vx = variant * 8 + int(local_x * 8.0);
        if (flip) {
            atlas_vx = variant * 8 + 7 - int(local_x * 8.0);
        }
        atlas_vx = clamp(atlas_vx, variant * 8, variant * 8 + 7);
        int atlas_vy = clamp(16 + int(local_y * 8.0), 16, 23);

        vec4 stamp_texel = texelFetch(grass_stamps, ivec2(atlas_vx, atlas_vy), 0);

        float texel_screen = texel_size / pixel_world;
        float fade = smoothstep(0.5, 1.0, texel_screen);

        if (stamp_texel.a > 0.5 && fade > 0.0) {
            float brightness = dot(stamp_texel.rgb, vec3(0.299, 0.587, 0.114));
            stamp_apply = (brightness - 0.5) * 2.0 * 0.3 * fade;
        }
    }

    patch_color += stamp_apply;
    patch_color = clamp(patch_color, 0.0, 1.0);

    return patch_color;
}
