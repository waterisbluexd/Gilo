shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;

#include "res://shaders/terrain/pixel_common.gdshaderinc"
#include "res://shaders/terrain/terrain_shadow.gdshaderinc"

uniform sampler2D shadow_map : filter_nearest;
uniform float shadow_scale = 1.0;
uniform vec2 shadow_origin = vec2(0.0, 0.0);
uniform float shadow_strength = 0.5;

varying vec3 world_position;

void fragment() {
    float shadow = sample_shadow(world_position.xz);
    ALBEDO = vec3(shadow);
}
