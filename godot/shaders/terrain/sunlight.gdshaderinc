#ifndef SUNLIGHT_INCLUDE
#define SUNLIGHT_INCLUDE

// Sunlight uniforms - driven by DirectionalLight3D
uniform vec3 sun_dir = vec3(-0.45, 0.62, -0.55);
uniform vec3 sun_color = vec3(1.0, 0.8823529412, 0.6392156863);
uniform float sun_energy = 1.0;
uniform bool shadows_on = true;

#endif
