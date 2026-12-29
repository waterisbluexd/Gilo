shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;

#include "res://shaders/pixel_common.gdshaderinc"

uniform vec3 light_dir = vec3(-0.45, 0.62, -0.55);

uniform float edge_light : hint_range(0.0, 1.0, 0.01) = 0.35;


uniform bool shadows_enabled = true;

uniform float shadow_darkness
    : hint_range(0.0, 1.0, 0.01) = 0.45;

uniform float shadow_strength
    : hint_range(0.0, 3.0, 0.01) = 1.0;

uniform float shadow_bands
    : hint_range(2.0, 8.0, 1.0) = 4.0;


uniform float grass_broad_scale
    : hint_range(0.01, 1.0, 0.01) = 0.10;

uniform float grass_broad_strength
    : hint_range(0.0, 0.4, 0.01) = 0.12;

uniform float grass_medium_scale
    : hint_range(0.05, 3.0, 0.05) = 0.55;

uniform float grass_medium_strength
    : hint_range(0.0, 0.25, 0.005) = 0.04;

uniform float grass_fine_scale
    : hint_range(0.1, 8.0, 0.1) = 3.0;

uniform float grass_fine_strength
    : hint_range(0.0, 0.1, 0.005) = 0.01;

uniform float grass_domain_warp
    : hint_range(0.0, 2.0, 0.05) = 0.55;

uniform float grass_contrast
    : hint_range(0.0, 2.0, 0.05) = 1.0;

uniform float dither_influence
    : hint_range(0.0, 0.5, 0.01) = 0.18;

uniform vec3 color_ground = vec3(0.522, 0.549, 0.176);

uniform vec3 color_grass_variation = vec3(0.651, 0.671, 0.161);

uniform vec3 color_shade = vec3(0.345, 0.420, 0.157);

uniform float patch_coverage
    : hint_range(0.0, 1.0, 0.01) = 0.50;

uniform float patch_distortion
    : hint_range(0.0, 2.0, 0.05) = 0.50;

uniform float edge_breakup_scale
    : hint_range(0.1, 5.0, 0.1) = 2.0;

uniform float edge_breakup_strength
    : hint_range(0.0, 0.5, 0.01) = 0.10;

uniform float color_patch_scale : hint_range(0.001, 1.0, 0.001) = 0.04;

uniform bool convert_srgb_to_linear = false;


varying vec3 world_position;
varying vec3 world_normal;
varying vec4 terrain_data;
varying vec2 terrain_aux;
varying vec4 terrain_appearance;


float grass_patch(float value, float low, float high) {
    return (smoothstep(low, high, value) - 0.5) * 2.0;
}

vec3 srgb_to_linear(vec3 c) {
    return mix(
        c / 12.92,
        pow((c + 0.055) / 1.055, vec3(2.4)),
        step(vec3(0.04045), c)
    );
}


void vertex() {
    world_position = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;

    world_normal = normalize(
        (MODEL_MATRIX * vec4(NORMAL, 0.0)).xyz
    );

    terrain_data = COLOR;
    terrain_aux = UV2;
    terrain_appearance = CUSTOM0;
}

void fragment() {
    vec3 n = normalize(world_normal);
    vec3 light = normalize(light_dir);

    float diffuse = max(dot(n, light), 0.0);

    float shade = 0.50
        + (diffuse - light.y) * 1.4
        + (n.y - 1.0) * 0.25;

    shade += edge_light * terrain_data.a;


    shade += (terrain_data.r - 0.5) * 0.16;

    shade += (
        vn(world_position * 7.5 + seed_off) - 0.5
    ) * 0.07 * fd(7.5);

    shade += (
        vn(world_position * 20.0 + seed_off.yzx) - 0.5
    ) * 0.04 * fd(20.0);


    float rock_weight = clamp(
        terrain_appearance.a, 0.0, 1.0
    );

    vec2 grass_position = world_position.xz;

    float warp = vn(vec3(
        grass_position * grass_broad_scale * 0.45,
        seed_off.y + 31.7
    ));

    grass_position += vec2(
        warp - 0.5,
        0.5 - warp
    ) * grass_domain_warp;

    float broad_grass = grass_patch(
        vn(vec3(
            grass_position * grass_broad_scale,
            seed_off.x + 11.3
        )),
        0.35, 0.70
    );

    float medium_grass = grass_patch(
        vn(vec3(
            grass_position * grass_medium_scale,
            seed_off.y + 23.9
        )),
        0.40, 0.70
    );

    float fine_grass = grass_patch(
        vn(vec3(
            grass_position * grass_fine_scale,
            seed_off.z + 47.1
        )),
        0.35, 0.72
    );

    float grass_variation =
        broad_grass * grass_broad_strength;

    grass_variation +=
        medium_grass * grass_medium_strength;

    grass_variation +=
        fine_grass * grass_fine_strength;

    shade += grass_variation
        * grass_contrast
        * (1.0 - rock_weight);


    float rock_detail = step(
        0.72,
        vn(vec3(
            (world_position.x + world_position.z) * 0.9,
            2.0,
            world_position.y * 0.7
        ))
    );

    shade += rock_weight * (0.04 - rock_detail * 0.14);

    shade += (
        step(0.975, terrain_data.g)
        - step(terrain_data.g, 0.025)
    ) * (1.0 - rock_weight) * 0.10;

    vec2 bayer_cell = floor(
        world_position.xz / max(pixel_world, 0.001)
    );

    int bayer_x = int(mod(mod(bayer_cell.x, 4.0) + 4.0, 4.0));
    int bayer_y = int(mod(mod(bayer_cell.y, 4.0) + 4.0, 4.0));

    float bay = BAY[bayer_y * 4 + bayer_x] / 16.0;

    float level = clamp(
        floor(
            clamp(shade, 0.0, 1.0) * 4.0
            + (bay - 0.5) * dither_influence
            + 0.5
        ),
        0.0, 4.0
    );

    float shade_multiplier = (level <= 2.0)
        ? mix(0.84, 1.00, level / 2.0)
        : mix(1.00, 1.08, (level - 2.0) / 2.0);
    float shadow_multiplier = 1.0;

    if (shadows_enabled) {
        float shadow = clamp(
            terrain_aux.x * shadow_strength,
            0.0, 1.0
        );

        float steps = max(shadow_bands - 1.0, 1.0);

        float shadow_level = floor(
            shadow * steps + 0.5
        ) / steps;

        shadow_multiplier =
            1.0 - shadow_level * shadow_darkness;
    }
    // Pixel-art grass patch selection using world-space coordinates.
    // Quantized to the pixel grid for stable, shimmer-free sampling.
    vec2 p_cell = floor(world_position.xz / pixel_world);

    // Domain warp: irregular, compact patch shapes
    float ws = color_patch_scale * 0.25;
    vec2 warp_off = vec2(
        vn(vec3(p_cell * ws, seed_off.x + 99.7)) * 2.0 - 1.0,
        vn(vec3(p_cell * ws + 100.0, seed_off.y + 99.7)) * 2.0 - 1.0
    );
    vec2 warped = p_cell + warp_off * patch_distortion;

    // Main patch noise
    float patch_n = vn(vec3(warped * color_patch_scale, seed_off.z + 7.3));

    // Edge breakup: perturb threshold only near patch boundaries
    float edge_n = vn(vec3(warped * edge_breakup_scale, seed_off.x + 47.1));
    float bd = abs(patch_n - patch_coverage);
    float edge_w = 1.0 - smoothstep(0.0, 0.15, bd);
    float effective_cov = patch_coverage + edge_n * edge_breakup_strength * edge_w;

    float is_grass = patch_n > effective_cov ? 1.0 : 0.0;

    // Fine clustered texture within grass patches only
    if (is_grass > 0.5) {
        float fine_n = vn(vec3(p_cell * grass_fine_scale, seed_off.y + 11.3));
        fine_n = smoothstep(0.35, 0.65, fine_n); // cluster shape
        fine_n = floor(fine_n * 5.0) / 5.0 - 0.5; // quantize, center around 0
        fine_n *= fd(grass_fine_scale); // distance attenuation

        patch_n += fine_n * grass_fine_strength * 0.25;
        is_grass = patch_n > patch_coverage ? 1.0 : 0.0;
    }

    vec3 patch_color = mix(color_ground, color_grass_variation, is_grass);

    // Mix with rock color where rock_weight is significant.
    vec3 rock_color = vec3(0.58, 0.57, 0.57);
    vec3 base_color = mix(patch_color, rock_color, rock_weight);

    // In biome blend zones, fall back to Rust's vertex-computed color.

    if (convert_srgb_to_linear) {
        base_color = srgb_to_linear(base_color);
    }

    ALBEDO = base_color
        * shade_multiplier
        * shadow_multiplier;

    ROUGHNESS = 1.0;
}