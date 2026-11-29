shader_type spatial;
render_mode unshaded, cull_back;
#include "res://shaders/pixel_common.gdshaderinc"

uniform vec3 light_dir = vec3(-0.45, 0.62, -0.55);
uniform float edge_light : hint_range(0.0, 1.0, 0.01) = 0.70;
uniform float golden_meadow : hint_range(0.0, 1.0, 0.01) = 0.35;
uniform float height_max : hint_range(1.0, 40.0, 0.1) = 24.0;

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
	float normalized_height = clamp(world_position.y / max(height_max, 0.001), 0.0, 1.0);
	float shade = 0.70 + (diffuse - light.y) * 2.2 + (n.y - 1.0) * 0.25;
	shade += edge_light * terrain_aux.y;
	shade -= terrain_aux.x * 0.22;
	shade += (terrain_data.r - 0.5) * 0.22;
	shade += (vn(world_position * 7.5 + seed_off) - 0.5) * 0.09 * fd(7.5);
	shade += (vn(world_position * 20.0 + seed_off.yzx) - 0.5) * 0.05 * fd(20.0);

	bool rock = n.y < 0.84 + (terrain_data.g - 0.5) * 0.06;
	int palette = 4;
	if (rock) {
		palette = terrain_data.b > 0.5 ? 0 : 1;
		shade += 0.04 - step(0.72, vn(vec3((world_position.x + world_position.z) * 0.9, 2.0, world_position.y * 0.7))) * 0.16;
	} else {
		float gold_signal = (terrain_data.r - 0.5) * 1.1
			+ clamp((normalized_height - 0.35) * 0.6, -0.3, 0.3)
			+ clamp(terrain_data.a, -0.2, 0.2);
		palette = gold_signal > 0.35 - golden_meadow * 0.7 ? 3 : 4;
		if (palette == 4 && terrain_data.a < -0.12) {
			palette = 6;
		}
		if (terrain_data.g > 0.975) {
			shade += 0.14;
		} else if (terrain_data.g < 0.025) {
			shade -= 0.14;
		}
	}

	ALBEDO = pal_col(palette, shade, FRAGCOORD.xy) * terrain_appearance.rgb;
	ROUGHNESS = 1.0;
}
