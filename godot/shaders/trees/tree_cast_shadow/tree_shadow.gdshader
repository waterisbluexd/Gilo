shader_type spatial;
render_mode unshaded, cull_back, fog_disabled;

uniform sampler2D shadow_mask : filter_nearest;
uniform vec3 shadow_color = vec3(0.2, 0.25, 0.18);
uniform float shadow_opacity = 0.45;
uniform bool shadow_enabled = true;
uniform vec2 mask_origin = vec2(-16.0, -16.0);
uniform float mask_size = 32.0;

varying vec3 world_position;

void vertex() {
	world_position = (MODEL_MATRIX * vec4(VERTEX, 1.0)).xyz;
}

void fragment() {
	vec2 world_xz = world_position.xz;
	vec2 uv = (world_xz - mask_origin) / mask_size;

	float in_bounds = (uv.x >= 0.0 && uv.x <= 1.0 && uv.y >= 0.0 && uv.y <= 1.0) ? 1.0 : 0.0;
	vec2 uv_clamped = clamp(uv, 0.0, 1.0);
	float mask = texture(shadow_mask, uv_clamped).r;
	float enabled = shadow_enabled ? 1.0 : 0.0;

	ALBEDO = shadow_color;
	ALPHA = mask * shadow_opacity * enabled * in_bounds;
}
