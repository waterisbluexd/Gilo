#ifndef SUNLIGHT_INCLUDE
#define SUNLIGHT_INCLUDE

uniform vec3 sun_dir = vec3(-0.45, 0.62, -0.55);
uniform vec3 sun_color = vec3(1.0);
uniform float sun_energy = 1.0;

uniform vec3 shade_tint = vec3(0.85, 0.92, 0.90);
uniform vec3 lit_tint = vec3(1.05, 1.03, 0.98);

uniform float shade_threshold : hint_range(0.0, 1.0, 0.01) = 0.08;
uniform float lit_threshold : hint_range(0.0, 1.0, 0.01) = 0.08;

void sunlight_tint(vec3 normal, inout vec3 color) {
    vec3 light_dir = normalize(sun_dir);
    vec3 n = normalize(normal);

    float s = dot(n, light_dir) - light_dir.y;

    float edge = max(fwidth(s), 0.001);

    float shade_zone = 1.0 - smoothstep(
        -shade_threshold - edge,
        -shade_threshold + edge,
        s
    );

    float lit_zone = smoothstep(
        lit_threshold - edge,
        lit_threshold + edge,
        s
    );

    float energy = clamp(sun_energy, 0.0, 1.0);

    color *= mix(
        vec3(1.0),
        shade_tint,
        shade_zone * energy
    );

    color *= mix(
        vec3(1.0),
        lit_tint * sun_color,
        lit_zone * energy
    );
}

#endif