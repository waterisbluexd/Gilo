shader_type spatial;
render_mode unshaded, cull_back, depth_draw_never;

uniform sampler2D DEPTH_TEXTURE : hint_depth_texture, filter_nearest;
uniform float water_level = 0.3;
uniform float dither_strength = 0.10;   // 0 = hard bands
uniform vec3 edge_color : source_color = vec3(0.82, 0.90, 0.88);

// muted grey-teal like the reference (shallow -> deep)
const vec3 PAL[4] = vec3[4](
	vec3(0.435, 0.620, 0.647),  // #6f9ea5
	vec3(0.325, 0.533, 0.580),  // #538894
	vec3(0.239, 0.439, 0.514),  // #3d7083
	vec3(0.173, 0.349, 0.447)   // #2c5972
);

// how see-through each band is (1 = solid)
const float ALPHAS[4] = float[4](0.50, 0.62, 0.74, 0.86);

float bayer4(vec2 p) {
	ivec2 i = ivec2(mod(p, 4.0));
	int idx = i.x + i.y * 4;
	float m[16] = float[16](0.0, 8.0, 2.0, 10.0,
	                        12.0, 4.0, 14.0, 6.0,
	                        3.0, 11.0, 1.0, 9.0,
	                        15.0, 7.0, 13.0, 5.0);
	return m[idx] / 16.0;
}

// water depth at a screen UV; returns -1 where there is no ground
float water_depth_at(vec2 uv, mat4 inv_proj, mat4 inv_view) {
	float raw = texture(DEPTH_TEXTURE, uv).r;
	if (raw >= 0.99999) {
		return -1.0;
	}
	vec4 vp = inv_proj * vec4(uv * 2.0 - 1.0, raw, 1.0);
	vec3 bed = (inv_view * vec4(vp.xyz / vp.w, 1.0)).xyz;
	return water_level - bed.y;
}

void fragment() {
	vec2 px = floor(FRAGCOORD.xy);
	vec2 texel = 1.0 / VIEWPORT_SIZE;
	vec2 uv = (px + 0.5) * texel;

	float depth = water_depth_at(uv, INV_PROJECTION_MATRIX, INV_VIEW_MATRIX);
	if (depth <= 0.002) {
		discard;
	}

	// one-pixel shoreline: any neighbouring pixel is land
	float nb = min(
		min(water_depth_at(uv + vec2(texel.x, 0.0), INV_PROJECTION_MATRIX, INV_VIEW_MATRIX),
		    water_depth_at(uv - vec2(texel.x, 0.0), INV_PROJECTION_MATRIX, INV_VIEW_MATRIX)),
		min(water_depth_at(uv + vec2(0.0, texel.y), INV_PROJECTION_MATRIX, INV_VIEW_MATRIX),
		    water_depth_at(uv - vec2(0.0, texel.y), INV_PROJECTION_MATRIX, INV_VIEW_MATRIX)));
	bool shore = nb <= 0.002;

	// depth bands with a light dither
	float d = depth + (bayer4(px) - 0.5) * dither_strength;
	int band = 0;
	if (d > 1.4) {
		band = 3;
	} else if (d > 0.7) {
		band = 2;
	} else if (d > 0.25) {
		band = 1;
	}

	vec3 col = PAL[band];
	float a = ALPHAS[band];
	if (shore) {
		col = edge_color;
		a = 0.95;
	}

	ALBEDO = col;
	ALPHA = a;
}