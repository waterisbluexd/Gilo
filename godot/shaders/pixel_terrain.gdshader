shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;

#include "res://shaders/pixel_common.gdshaderinc"
#include "res://shaders/terrain/grass.gdshaderinc"
#include "res://shaders/terrain/rock.gdshaderinc"
#include "res://shaders/terrain/shade.gdshaderinc"
#include "res://shaders/terrain/shadow.gdshaderinc"
#include "res://shaders/terrain/sunlight.gdshaderinc"

uniform bool convert_srgb_to_linear = false;
uniform bool tree_shadows_enabled = true;
uniform bool gpu_tree_shadows_enabled = false;
uniform sampler2D gpu_tree_shadow_mask : filter_nearest;
uniform vec2 gpu_tree_shadow_origin = vec2(0.0);
uniform vec2 gpu_tree_shadow_size = vec2(64.0);
uniform vec3 gpu_tree_shadow_color = vec3(0.2, 0.25, 0.18);
uniform float gpu_tree_shadow_opacity = 0.45;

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

    // Terrain shadow (baked) and tree shadow (baked) are separate channels.
    float terrain_shadow = baked_shadow(terrain_aux.x);
    float tree_shadow = baked_shadow(terrain_aux.y);

    if (!tree_shadows_enabled) {
        tree_shadow = 1.0;
    } else if (gpu_tree_shadows_enabled) {
        vec2 gpu_uv = (world_position.xz - gpu_tree_shadow_origin)
            / gpu_tree_shadow_size;
        float gpu_in_bounds = (gpu_uv.x >= 0.0 && gpu_uv.x <= 1.0
            && gpu_uv.y >= 0.0 && gpu_uv.y <= 1.0) ? 1.0 : 0.0;
        vec2 gpu_uv_clamped = clamp(gpu_uv, 0.0, 1.0);
        float gpu_mask = texture(gpu_tree_shadow_mask, gpu_uv_clamped).r;
        float gpu_amount = gpu_mask * gpu_tree_shadow_opacity * gpu_in_bounds;
        base_color = mix(base_color, base_color * gpu_tree_shadow_color,
            gpu_amount);
        tree_shadow = 1.0;
    }

    ALBEDO = base_color * tree_shadow;
    ROUGHNESS = 1.0;
}
