shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;
#include "res://shaders/pixel_common.gdshaderinc"

uniform vec3 light_dir = vec3(-0.45, 0.62, -0.55);
uniform float edge_light : hint_range(0.0, 1.0, 0.01) = 0.35;
uniform float grass_broad_scale : hint_range(0.01, 1.0, 0.01) = 0.10;
uniform float grass_broad_strength : hint_range(0.0, 0.4, 0.01) = 0.12;
uniform float grass_medium_scale : hint_range(0.05, 3.0, 0.05) = 0.55;
uniform float grass_medium_strength : hint_range(0.0, 0.25, 0.005) = 0.04;
uniform float grass_fine_scale : hint_range(0.1, 8.0, 0.1) = 3.0;
uniform float grass_fine_strength : hint_range(0.0, 0.1, 0.005) = 0.01;
uniform float grass_domain_warp : hint_range(0.0, 2.0, 0.05) = 0.55;
uniform float grass_contrast : hint_range(0.0, 2.0, 0.05) = 1.0;
uniform float dither_influence : hint_range(0.0, 0.5, 0.01) = 0.18;

// Optional: set to true ONLY if your CUSTOM0 colors look slightly too bright/chalky
// (happens when sRGB hex values are passed into CUSTOM0 without converting to linear)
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
	return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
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

	// Centered at 0.5 on flat ground so neutral terrain stays at exact base color (1.0x)
	float shade = 0.50 + (diffuse - light.y) * 1.4 + (n.y - 1.0) * 0.25;
	shade += edge_light * terrain_aux.y;
	shade -= terrain_aux.x * 0.18;
	shade += (terrain_data.r - 0.5) * 0.16;
	shade += (vn(world_position * 7.5 + seed_off) - 0.5) * 0.07 * fd(7.5);
	shade += (vn(world_position * 20.0 + seed_off.yzx) - 0.5) * 0.04 * fd(20.0);

	float rock_weight = clamp(terrain_appearance.a, 0.0, 1.0);
	vec2 grass_position = world_position.xz;
	float warp = vn(vec3(grass_position * grass_broad_scale * 0.45, seed_off.y + 31.7));
	grass_position += vec2(warp - 0.5, 0.5 - warp) * grass_domain_warp;

	float broad_grass = grass_patch(vn(vec3(grass_position * grass_broad_scale, seed_off.x + 11.3)), 0.35, 0.70);
	float medium_grass = grass_patch(vn(vec3(grass_position * grass_medium_scale, seed_off.y + 23.9)), 0.40, 0.70);
	float fine_grass = grass_patch(vn(vec3(grass_position * grass_fine_scale, seed_off.z + 47.1)), 0.35, 0.72);

	float grass_variation = broad_grass * grass_broad_strength;
	grass_variation += medium_grass * grass_medium_strength;
	grass_variation += fine_grass * grass_fine_strength;
	shade += grass_variation * grass_contrast * (1.0 - rock_weight);

	float rock_detail = step(0.72, vn(vec3((world_position.x + world_position.z) * 0.9, 2.0, world_position.y * 0.7)));
	shade += rock_weight * (0.04 - rock_detail * 0.14);
	shade += (step(0.975, terrain_data.g) - step(terrain_data.g, 0.025)) * (1.0 - rock_weight) * 0.10;

	vec2 bayer_cell = floor(world_position.xz / max(pixel_world, 0.001));
	int bayer_x = int(mod(mod(bayer_cell.x, 4.0) + 4.0, 4.0));
	int bayer_y = int(mod(mod(bayer_cell.y, 4.0) + 4.0, 4.0));
	float bay = BAY[bayer_y * 4 + bayer_x] / 16.0;

	// 5 discrete bands centered on 1.0 (true color) at level 2:
	// Level 0: 0.84 | Level 1: 0.92 | Level 2: 1.00 | Level 3: 1.04 | Level 4: 1.08
	float level = clamp(floor(clamp(shade, 0.0, 1.0) * 4.0 + (bay - 0.5) * dither_influence + 0.5), 0.0, 4.0);
	float shade_multiplier = (level <= 2.0)
		? mix(0.84, 1.00, level / 2.0)
		: mix(1.00, 1.08, (level - 2.0) / 2.0);

	vec3 base_color = convert_srgb_to_linear ? srgb_to_linear(terrain_appearance.rgb) : terrain_appearance.rgb;

	ALBEDO = base_color * shade_multiplier;
	ROUGHNESS = 1.0;
}