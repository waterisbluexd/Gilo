shader_type spatial;
render_mode unshaded, cull_disabled, depth_draw_opaque;

uniform sampler2D DEPTH_TEXTURE : hint_depth_texture, filter_nearest;
uniform float water_level = 0.3;
uniform float ocean_threshold_low = 0.36;
uniform float ocean_threshold_high = 0.46;
uniform float pond_threshold_low = 0.62;
uniform float pond_threshold_high = 0.85;
uniform float river_threshold_inner = 3.0;
uniform float river_threshold_outer = 9.0;
uniform float river_spacing = 220.0;
uniform float river_offset = 20.0;
float hash2(vec2 point) {
	return fract(sin(dot(point, vec2(127.1, 311.7))) * 43758.5453);
}

float value_noise(vec2 point) {
	vec2 cell = floor(point);
	vec2 fraction = fract(point);
	fraction = fraction * fraction * (3.0 - 2.0 * fraction);
	float a = hash2(cell);
	float b = hash2(cell + vec2(1.0, 0.0));
	float c = hash2(cell + vec2(0.0, 1.0));
	float d = hash2(cell + vec2(1.0, 1.0));
	return mix(mix(a, b, fraction.x), mix(c, d, fraction.x), fraction.y);
}

float fbm(vec2 point) {
	float amplitude = 1.0;
	float frequency = 1.0;
	float total = 0.0;
	float weight = 0.0;
	for (int octave = 0; octave < 3; octave++) {
		total += value_noise(point * frequency) * amplitude;
		weight += amplitude;
		amplitude *= 0.45;
		frequency *= 2.0;
	}
	return total / weight;
}

float positive_mod(float value, float divisor) {
	return mod(mod(value, divisor) + divisor, divisor);
}

float river_distance(vec2 world_xz) {
	float bend = 14.0 * sin(world_xz.y * 0.045) + 6.0 * sin(world_xz.y * 0.11 + 1.7);
	float offset_x = world_xz.x - bend - river_offset;
	return abs(positive_mod(offset_x + river_spacing * 0.5, river_spacing) - river_spacing * 0.5);
}

void fragment() {
	vec3 wpos = (INV_VIEW_MATRIX * vec4(VERTEX, 1.0)).xyz;
	float raw_depth = texture(DEPTH_TEXTURE, SCREEN_UV).r;
	float depth = 0.0;
	if (raw_depth < 0.99999) {
		vec4 v = INV_PROJECTION_MATRIX * vec4(SCREEN_UV * 2.0 - 1.0, raw_depth, 1.0);
		vec3 bed = (INV_VIEW_MATRIX * vec4(v.xyz / v.w, 1.0)).xyz;
		depth = wpos.y - bed.y;
	}
	float depth_band = step(0.25, depth) + step(0.75, depth) + step(1.5, depth);
	vec3 shallow = vec3(0.24, 0.69, 0.72);
	vec3 middle = vec3(0.12, 0.48, 0.62);
	vec3 deep = vec3(0.07, 0.29, 0.47);
	vec3 abyss = vec3(0.045, 0.19, 0.34);
	vec3 water_color = shallow;
	water_color = mix(water_color, middle, step(1.0, depth_band));
	water_color = mix(water_color, deep, step(2.0, depth_band));
	water_color = mix(water_color, abyss, step(3.0, depth_band));

	vec2 p = floor(wpos.xz * 8.0) / 8.0;
	float pond_noise = value_noise(p * 0.05 + vec2(40.0, 70.0));
	float pond_mask = smoothstep(pond_threshold_low, pond_threshold_high, pond_noise);
	float distance_to_river = river_distance(p);
	float river_mask = 1.0 - smoothstep(river_threshold_inner, river_threshold_outer, distance_to_river);
	float ocean_noise = fbm(p * 0.004 + vec2(100.0));
	float ocean_mask = 1.0 - smoothstep(ocean_threshold_low, ocean_threshold_high, ocean_noise);

	float swell = sin(p.x * 0.025 + sin(p.y * 0.018) + TIME * 0.22);
	swell += sin(p.y * 0.035 - p.x * 0.009 + TIME * 0.13) * 0.5;
	water_color += vec3(0.035, 0.08, 0.09) * smoothstep(0.2, 0.8, swell) * ocean_mask;

	float pond_ripple = abs(sin(length(p * 0.11) + pond_noise * 5.0 - TIME * 0.25 + depth));
	float pond_lines = 1.0 - smoothstep(0.06, 0.2, pond_ripple);
	water_color = mix(water_color, vec3(0.38, 0.77, 0.76), pond_lines * pond_mask * 0.42);

	float river_flow = fract(p.y * 0.045 - TIME * 0.12 + sin(p.y * 0.035) * 0.08 + depth * 0.02);
	float river_streak = 1.0 - smoothstep(0.08, 0.24, abs(river_flow - 0.5));
	water_color = mix(water_color, vec3(0.38, 0.82, 0.82), river_streak * river_mask * 0.5);

	float foam = 1.0 - smoothstep(0.015, 0.1, depth);
	float foam_noise = value_noise(p * 0.32 + vec2(TIME * 0.08, 0.0));
	foam *= smoothstep(0.38, 0.72, foam_noise);
	water_color = mix(water_color, vec3(0.82, 0.91, 0.83), foam * 0.82);

	ALBEDO = water_color;
	ROUGHNESS = 1.0;
}