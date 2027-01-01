shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;

#include "res://shaders/pixel_common.gdshaderinc"
#include "res://shaders/terrain/grass.gdshaderinc"
#include "res://shaders/terrain/rock.gdshaderinc"
#include "res://shaders/terrain/shade.gdshaderinc"
#include "res://shaders/terrain/shadow.gdshaderinc"
#include "res://shaders/terrain/sunlight.gdshaderinc"

uniform bool convert_srgb_to_linear = false;

uniform bool terrain_shadows_enabled = true;
uniform float terrain_shadow_bands : hint_range(2.0, 8.0, 1.0) = 4.0;
uniform float terrain_shadow_darkness : hint_range(0.0, 1.0, 0.01) = 0.65;
uniform float terrain_shadow_strength : hint_range(0.0, 3.0, 0.01) = 1.0;

uniform bool tree_shadows_enabled = true;
uniform float tree_shadow_bands : hint_range(2.0, 8.0, 1.0) = 4.0;
uniform float tree_shadow_darkness : hint_range(0.0, 1.0, 0.01) = 0.45;
uniform float tree_shadow_strength : hint_range(0.0, 3.0, 0.01) = 1.0;

uniform bool gpu_tree_shadows_enabled = false;
uniform int tree_shadow_debug_mode = 0;
uniform sampler2D gpu_tree_shadow_mask : filter_nearest;
uniform vec2 gpu_tree_shadow_origin = vec2(0.0);
uniform vec2 gpu_tree_shadow_size = vec2(64.0);
uniform vec3 tree_shadow_color = vec3(1.0);
uniform float tree_shadow_opacity = 1.0;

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
    float shade = shade_base(
    world_position,
    world_normal,
    terrain_data,
    terrain_appearance
	);

    vec3 patch_color = grass_color(
        world_position,
        terrain_appearance
    );

    patch_color = shade_modulate(
        patch_color,
        shade,
        shade_amount
    );

    float rock_weight;
    vec3 rock_color;

    rock_shading(
        terrain_data,
        terrain_appearance,
        world_position,
        shade,
        rock_weight,
        rock_color
    );

    // Combine grass and rock before directional sunlight.
    vec3 base_color = mix(
        patch_color,
        rock_color,
        rock_weight
    );

    // Apply sunlight consistently to the entire terrain.
    sunlight_tint(
        normalize(world_normal),
        base_color
    );

    if (convert_srgb_to_linear) {
        base_color = srgb_to_linear(base_color);
    }

    // Bayer dithering for light level quantization (artistic, separate from biome selection)
    vec2 bayer_cell = floor(world_position.xz / max(pixel_world, 0.001));
    int bayer_x = int(mod(mod(bayer_cell.x, 4.0) + 4.0, 4.0));
    int bayer_y = int(mod(mod(bayer_cell.y, 4.0) + 4.0, 4.0));
    float bay = BAY[bayer_y * 4 + bayer_x] / 16.0;

    float light_level = 1.0;

    // Terrain and tree shadows remain separate data channels.
    float terrain_shadow = baked_shadow(
        terrain_aux.x,
        terrain_shadow_bands,
        terrain_shadow_darkness,
        terrain_shadow_strength,
        terrain_shadows_enabled
    );
    float tree_shadow = 1.0;

    if (tree_shadows_enabled) {
        float shadow_mask = 0.0;

        if (gpu_tree_shadows_enabled) {
            vec2 gpu_uv = (world_position.xz - gpu_tree_shadow_origin)
                / gpu_tree_shadow_size;
            float gpu_in_bounds = (gpu_uv.x >= 0.0 && gpu_uv.x <= 1.0
                && gpu_uv.y >= 0.0 && gpu_uv.y <= 1.0) ? 1.0 : 0.0;
            vec2 gpu_uv_clamped = clamp(gpu_uv, 0.0, 1.0);
            shadow_mask = texture(gpu_tree_shadow_mask, gpu_uv_clamped).r
                * gpu_in_bounds;

            if (tree_shadow_debug_mode == 2) {
                base_color = vec3(shadow_mask);
            }
        } else {
            shadow_mask = clamp(terrain_aux.y, 0.0, 1.0);

            if (tree_shadow_debug_mode == 1) {
                base_color = vec3(shadow_mask);
            }
        }

        if ((tree_shadow_debug_mode == 0)
            || (gpu_tree_shadows_enabled && tree_shadow_debug_mode != 2)
            || (!gpu_tree_shadows_enabled && tree_shadow_debug_mode != 1)) {
            float effective_mask = clamp(shadow_mask * tree_shadow_opacity, 0.0, 1.0);
            tree_shadow = baked_shadow(
                effective_mask,
                tree_shadow_bands,
                tree_shadow_darkness,
                tree_shadow_strength,
                tree_shadows_enabled
            );
            float shadow_amount = clamp(1.0 - tree_shadow, 0.0, 1.0);
            vec3 shadow_tint = mix(vec3(1.0), tree_shadow_color, shadow_amount);
            base_color *= shadow_tint;
        }
    }

    ALBEDO = base_color * terrain_shadow * tree_shadow;
    ROUGHNESS = 1.0;
}
