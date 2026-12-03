
shader_type canvas_item;

uniform sampler2D SCREEN_TEXTURE : hint_screen_texture, filter_linear_mipmap;

uniform float limit : hint_range(0.0, 0.5) = 0.32;
uniform float blur : hint_range(0.0, 5.0) = 2.0;
uniform float intensity : hint_range(0.0, 0.5) = 0.14;
uniform bool debug = false;

void fragment() {
    if (UV.y < limit) {
        float fade = 1.0 - smoothstep(limit - intensity, limit, UV.y);
        vec4 color = textureLod(SCREEN_TEXTURE, SCREEN_UV, blur);

        COLOR = debug ? vec4(1.0) : color;
        COLOR.a = fade;
    }
    else if (UV.y > 1.0 - limit) {
        float fade = 1.0 - smoothstep(limit - intensity, limit, 1.0 - UV.y);
        vec4 color = textureLod(SCREEN_TEXTURE, SCREEN_UV, blur);

        COLOR = debug ? vec4(1.0) : color;
        COLOR.a = fade;
    }
    else {
        COLOR = vec4(0.0);
    }
}
