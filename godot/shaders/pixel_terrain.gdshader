shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;

#include "res://shaders/pixel_common.gdshaderinc"

// Lighting - Lighting group
uniform vec3 light_dir : source_color = vec3(-0.45, 0.62, -0.55) /** Direction of the main light source */;
uniform vec3 sun_color = vec3(1.0, 0.8823529412, 0.6392156863) /** Sunlight color (#FFE1A3) */;
uniform float sun_energy = 1.0 /** Sunlight energy multiplier */;
uniform float sunlight_strength = 0.4 /** Sunlight strength on terrain (0-1) */;
uniform float edge_light : hint_range(0.0, 1.0, 0.01) = 0.35 /** Brightens edges based on rock weight */;

uniform bool shadows_enabled = true /** Enable shadow shading */;
uniform float shadow_darkness : hint_range(0.0, 1.0, 0.01) = 0.45 /** How dark shadows get */;
uniform float shadow_strength : hint_range(0.0, 3.0, 0.01) = 1.0 /** Shadow intensity multiplier */;
uniform float shadow_bands : hint_range(2.0, 8.0, 1.0) = 4.0 /** Number of shadow steps */;

// Palette (sRGB) - Colors group
uniform vec3 biome_palette[28];
uniform float biome_influence[4];

// Texture - Details group
uniform float texel_size : hint_range(0.001, 5.0, 0.001) = 0.5 /** World size of one texture texel */;
uniform float row_jitter : hint_range(0.0, 1.0, 0.01) = 0.1 /** Sideways offset per screen row */;
uniform float shade_amount : hint_range(0.0, 1.0, 0.01) = 0.3 /** Strength of shade modulation */;

// Paint - Bands group
uniform float seed : hint_range(0.0, 1000.0, 1.0) = 0.0 /** Random seed for all noise */;
uniform float band_scale : hint_range(0.0001, 1.0, 0.0001) = 0.001 /** Scale of band noise pattern */;
uniform float warp_amount : hint_range(0.0, 1.0, 0.01) = 1.0 /** Amount of domain warping */;
uniform float tone_share_0 : hint_range(0.0, 1.0, 0.001) = 0.25 /** Threshold for tone 0 */;
uniform float tone_share_1 : hint_range(0.0, 1.0, 0.001) = 0.37 /** Threshold for tone 1 */;
uniform float tone_share_2 : hint_range(0.0, 1.0, 0.001) = 0.42 /** Threshold for tone 2 */;
uniform float tone_share_3 : hint_range(0.0, 1.0, 0.001) = 0.61 /** Threshold for tone 3 */;
uniform float tone_share_4 : hint_range(0.0, 1.0, 0.001) = 0.74 /** Threshold for tone 4 */;
uniform float clump_count : hint_range(0.0, 1.0, 0.01) = 0.15 /** Density of clump stamps */;
uniform float clump_size : hint_range(0.01, 2.0, 0.01) = 0.4 /** Size/intensity of clump stamps */;
uniform float flower_count : hint_range(0.0, 1.0, 0.01) = 0.05 /** Density of flower stamps */;

// Macro - Bands group
uniform float macro_scale : hint_range(0.001, 1.0, 0.001) = 0.008 /** Scale of regional macro noise */;
uniform float macro_strength : hint_range(0.0, 1.0, 0.01) = 0.15 /** Coverage shift from macro */;
uniform float macro_tint : hint_range(0.0, 1.0, 0.01) = 0.10 /** Hue shift from macro */;

// Stamp atlas
uniform sampler2D grass_stamps : source_color, filter_nearest /** Atlas of clump and flower stamps */;

uniform float dither_influence : hint_range(0.0, 0.5, 0.01) = 0.18 /** Bayer dither strength */;
uniform bool convert_srgb_to_linear = false /** Convert sRGB colors to linear space */;

varying vec3 world_position;
varying vec3 world_normal;
varying vec4 terrain_data;
varying vec2 terrain_aux;
varying vec4 terrain_appearance;

vec3 srgb_to_linear(vec3 c) {
    return mix(
        c / 12.92,
        pow((c + 0.055) / 1.055, vec3(2.4)),
        step(vec3(0.04045), c)
    );
}

void vertex() {
    world_position = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
    world_normal = normalize((MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz);
    terrain_data = COLOR;
    terrain_aux = UV2;
    terrain_appearance = CUSTOM0;
}

void fragment() {
    vec3 n = normalize(world_normal);
    vec3 light = normalize(light_dir);
    float diffuse = max(dot(n, light), 0.0);

    // Apply sun color, energy, and strength for dynamic sunlight
    float sun_factor = diffuse * sun_energy * sunlight_strength;
    float shade = 0.50 + (sun_factor - light.y) * 1.4 + (n.y - 1.0) * 0.25;
    shade += edge_light * terrain_data.a;
    shade += (terrain_data.r - 0.5) * 0.16;
    shade += (vn(world_position * 7.5 + seed_off) - 0.5) * 0.07 * fd(7.5);
    shade += (vn(world_position * 20.0 + seed_off.yzx) - 0.5) * 0.04 * fd(20.0);

    float rock_weight = clamp(terrain_appearance.a, 0.0, 1.0);

    // ---- Macro noise (regional variation: shifts coverage and hue) ----
    float macro_n = vn(vec3(world_position.xz * macro_scale, seed));
    float coverage_shift = macro_n * macro_strength;
    float hue_shift = macro_n * macro_tint;

    // ---- Domain-warped band noise ----
    // Reference: grids 14x22 warp; 9x15, 21x34, 55x89 weighted .6/.28/.12; warp .055/.04
    vec2 p = world_position.xz * band_scale;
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

    // ---- Tone thresholds (fixed sliders) ----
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
        vec2 cell = floor(world_position.xz / pixel_world);
        float bay = BAY[int(mod(cell.y, 4.0)) * 4 + int(mod(cell.x, 4.0))] / 16.0;
        tone = bay > 0.5 ? 2 : 1;
    } else if (band_n < t3) {
        tone = 3;
    } else if (band_n < t4) {
        tone = 4;
    } else {
        tone = 5;
    }

    // ---- Base color from 7-color palette ----
    // Default palette colors (used when biome_influence[biome_idx] == 0).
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
    // terrain_appearance.rgb = [w0, w1, w2], w3 = 1.0 - w0 - w1 - w2.
    float w0 = terrain_appearance.r;
    float w1 = terrain_appearance.g;
    float w2 = terrain_appearance.b;

    // Bayer dither value for biome selection and later dithering.
    vec2 bayer_cell = floor(world_position.xz / max(pixel_world, 0.001));
    int bayer_x = int(mod(mod(bayer_cell.x, 4.0) + 4.0, 4.0));
    int bayer_y = int(mod(mod(bayer_cell.y, 4.0) + 4.0, 4.0));
    float bay = BAY[bayer_y * 4 + bayer_x] / 16.0;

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
    // Shift toward the next tone in the palette.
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
    float row = floor(world_position.z / pixel_world);
    float row_off = vn(vec3(row, seed + 100.0, 0.0)) * row_jitter * pixel_world;
    vec2 offset_pos = world_position.xz + vec2(row_off, 0.0);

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

    // ---- Apply shade steps lightly (keep palette accurate) ----
    patch_color = mix(patch_color, patch_color * (1.0 - shade * shade_amount * 0.25), shade_amount * 0.15);

    // ---- Rock, water, tree shading (preserved) ----
    float rock_detail = step(0.72, vn(vec3((world_position.x + world_position.z) * 0.9, 2.0, world_position.y * 0.7)));
    shade += rock_weight * (0.04 - rock_detail * 0.14);
    shade += (step(0.975, terrain_data.g) - step(terrain_data.g, 0.025)) * (1.0 - rock_weight) * 0.10;

    vec3 rock_color = vec3(0.58, 0.57, 0.57);
    vec3 base_color = mix(patch_color, rock_color, rock_weight);

    if (convert_srgb_to_linear) {
        base_color = srgb_to_linear(base_color);
    }

    // ---- Bayer dither ----
    float level = clamp(
        floor(clamp(shade, 0.0, 1.0) * 4.0 + (bay - 0.5) * dither_influence + 0.5),
        0.0, 4.0
    );

    float shade_multiplier = (level <= 2.0) ? mix(0.84, 1.00, level / 2.0) : mix(1.00, 1.08, (level - 2.0) / 2.0);
    float shadow_multiplier = 1.0;

    if (shadows_enabled) {
        float shadow = clamp(terrain_aux.x * shadow_strength, 0.0, 1.0);
        float steps = max(shadow_bands - 1.0, 1.0);
        float shadow_level = floor(shadow * steps + 0.5) / steps;
        shadow_multiplier = 1.0 - shadow_level * shadow_darkness;
    }

    ALBEDO = base_color * shade_multiplier * shadow_multiplier;

    // Subtle sun color tint on lit surfaces
    ALBEDO *= mix(vec3(1.0), sun_color, diffuse * sun_energy * sunlight_strength * 0.5);
    ROUGHNESS = 1.0;
}
