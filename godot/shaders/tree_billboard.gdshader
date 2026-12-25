shader_type spatial;
render_mode unshaded, cull_disabled;

uniform sampler2D albedo_tex : filter_nearest, repeat_disable;
uniform float alpha_scissor_threshold : hint_range(0.0, 1.0) = 0.5;

uniform bool color_overlay_enabled = true;
uniform vec4 albedo_color : source_color = vec4(1.0);
uniform float color_overlay_strength : hint_range(0.0, 1.0, 0.01) = 0.3;

uniform bool tree_wind_enabled = true;
uniform float tree_wind_strength : hint_range(0.0, 1.0) = 0.05;
uniform float tree_wind_speed : hint_range(0.0, 10.0) = 2.0;

uniform bool dithering_enabled = true;
uniform float color_levels : hint_range(2.0, 32.0, 1.0) = 16.0;
uniform float dither_strength : hint_range(0.0, 1.0) = 0.5;

float hash1(vec3 p) {
    p = fract(p * vec3(443.897, 441.423, 437.195));
    p += dot(p, p.yzx + 19.19);
    return fract((p.x + p.y) * p.z);
}

float bayer4(vec2 pos) {
    int x = int(mod(pos.x, 4.0));
    int y = int(mod(pos.y, 4.0));

    float matrix[16] = float[](
         0.0,  8.0,  2.0, 10.0,
        12.0,  4.0, 14.0,  6.0,
         3.0, 11.0,  1.0,  9.0,
        15.0,  7.0, 13.0,  5.0
    );

    return (matrix[y * 4 + x] + 0.5) / 16.0;
}

void vertex() {
    vec3 tree_pos = MODEL_MATRIX[3].xyz;

    float phase = hash1(tree_pos) * 6.283185;
    float height_factor = 1.0 - UV.y;
    height_factor *= height_factor;

    if (tree_wind_enabled) {
        float sway = sin(TIME * tree_wind_speed + phase)
            * tree_wind_strength
            * height_factor;

        VERTEX.x += sway;
    }

    vec3 up = vec3(0.0, 1.0, 0.0);

    vec3 right = INV_VIEW_MATRIX[0].xyz;
    right.y = 0.0;
    right = normalize(right);

    vec3 forward = normalize(cross(right, up));

    vec3 instance_scale = vec3(
        length(MODEL_MATRIX[0].xyz),
        length(MODEL_MATRIX[1].xyz),
        length(MODEL_MATRIX[2].xyz)
    );

    mat4 billboard = mat4(
        vec4(right * instance_scale.x, 0.0),
        vec4(up * instance_scale.y, 0.0),
        vec4(forward * instance_scale.z, 0.0),
        MODEL_MATRIX[3]
    );

    MODELVIEW_MATRIX = VIEW_MATRIX * billboard;
}

void fragment() {
    vec4 tex = texture(albedo_tex, UV);

    if (tex.a < alpha_scissor_threshold) {
        discard;
    }

    vec3 color = tex.rgb;

    if (color_overlay_enabled) {
        color = mix(
            color,
            color * albedo_color.rgb,
            color_overlay_strength
        );
    }

    if (dithering_enabled) {
        float threshold = bayer4(FRAGCOORD.xy);
        float offset = (threshold - 0.5) * dither_strength;

        color = floor(color * color_levels + offset + 0.5)
            / color_levels;

        color = clamp(color, vec3(0.0), vec3(1.0));
    }

    ALBEDO = color;
}