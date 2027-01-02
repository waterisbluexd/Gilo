#ifndef SUNLIGHT_INCLUDE
#define SUNLIGHT_INCLUDE

// Sunlight uniforms - driven by DirectionalLight3D
uniform vec3 sun_dir = vec3(-0.45, 0.62, -0.55);
uniform vec3 sun_color = vec3(1.0, 0.8823529412, 0.6392156863);
uniform float sun_energy = 1.0;

// Uniform stylized sunlight tint
uniform vec3 lit_tint = vec3(1.02, 1.01, 0.99);

void sunlight_tint(vec3 normal, inout vec3 color) {
    float energy = clamp(sun_energy, 0.0, 1.0);

    color *= mix(
        vec3(1.0),
        lit_tint * sun_color,
        energy * 0.5
    );
}

#endif