shader_type spatial;
render_mode unshaded, cull_back;
#include "res://shaders/pixel_common.gdshaderinc"

uniform vec3 light_dir = vec3(-0.45, 0.62, -0.55);
uniform float edge_light : hint_range(0.0, 1.0, 0.01) = 0.70;

varying vec3 world_position;
varying vec3 world_normal;
varying vec4 terrain_data;
varying vec2 terrain_aux;
varying vec4 terrain_appearance;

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
	float shade = 0.70 + (diffuse - light.y) * 2.2 + (n.y - 1.0) * 0.25;
	shade += edge_light * terrain_aux.y;
	shade -= terrain_aux.x * 0.22;
	shade += (terrain_data.r - 0.5) * 0.22;
	shade += (vn(world_position * 7.5 + seed_off) - 0.5) * 0.09 * fd(7.5);
	shade += (vn(world_position * 20.0 + seed_off.yzx) - 0.5) * 0.05 * fd(20.0);

	float rock_weight = clamp(terrain_appearance.a, 0.0, 1.0);
	float rock_detail = step(0.72, vn(vec3((world_position.x + world_position.z) * 0.9, 2.0, world_position.y * 0.7)));
	shade += rock_weight * (0.04 - rock_detail * 0.16);
	shade += (step(0.975, terrain_data.g) - step(terrain_data.g, 0.025)) * (1.0 - rock_weight) * 0.14;

	ivec2 pixel = ivec2(mod(floor(FRAGCOORD.xy), 4.0));
	float bay = BAY[pixel.y * 4 + pixel.x] / 16.0;
	float level = clamp(floor(clamp(shade, 0.0, 1.0) * 4.0 + (bay - 0.5) * 0.22 + 0.5), 0.0, 4.0);
	float shade_multiplier = 0.58 + level * 0.12;

	ALBEDO = terrain_appearance.rgb * shade_multiplier;
	ROUGHNESS = 1.0;
}
