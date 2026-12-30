shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;

#include "res://shaders/pixel_common.gdshaderinc"
#include "res://shaders/terrain/grass.gdshaderinc"
#include "res://shaders/terrain/rock.gdshaderinc"
#include "res://shaders/terrain/shade.gdshaderinc"
#include "res://shaders/terrain/shadow.gdshaderinc"
#include "res://shaders/terrain/sunlight.gdshaderinc"

uniform bool convert_srgb_to_linear = false;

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
    float shade = shade_base(world_position, world_normal, terrain_data, terrain_appearance, sun_dir);

    vec2 bayer_cell = floor(world_position.xz / max(pixel_world, 0.001));
    int bayer_x = int(mod(mod(bayer_cell.x, 4.0) + 4.0, 4.0));
    int bayer_y = int(mod(mod(bayer_cell.y, 4.0) + 4.0, 4.0));
    float bay = BAY[bayer_y * 4 + bayer_x] / 16.0;

    vec3 patch_color = grass_color(world_position, terrain_appearance, bay);

    patch_color = shade_modulate(patch_color, shade, shade_amount);

    // Stylized sunlight tint based on slope vs sun direction
    vec3 n = normalize(world_normal);
    float s = dot(n, sun_dir) - sun_dir.y;
    float edge = fwidth(s);
    float shade_zone = smoothstep(-shade_threshold - edge, -shade_threshold + edge, s);
    float lit_zone = smoothstep(lit_threshold - edge, lit_threshold + edge, s);
    patch_color = mix(patch_color, patch_color * shade_tint, shade_zone * shade_amount * sun_energy);
    patch_color = mix(patch_color, patch_color * lit_tint * sun_color, lit_zone * shade_amount * sun_energy);

    float rock_weight;
    vec3 rock_color;
    rock_shading(terrain_data, terrain_appearance, world_position, shade, rock_weight, rock_color);

    vec3 base_color = mix(patch_color, rock_color, rock_weight);

    if (convert_srgb_to_linear) {
        base_color = srgb_to_linear(base_color);
    }

    float light_level = shade_multiplier(shade, bay, dither_influence);
    float shadow_level = baked_shadow(terrain_aux);

    ALBEDO = base_color * light_level * shadow_level;
    ROUGHNESS = 1.0;
}
