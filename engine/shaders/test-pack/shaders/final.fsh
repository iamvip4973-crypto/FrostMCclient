#version 120
#include "/lib/settings.glsl"
varying vec2 uv;
uniform sampler2D colortex0;
void main() {
	vec3 c = texture2D(colortex0, uv).rgb;
	#if LOOK == 1
	c *= vec3(1.05, 1.0, 0.92);
	#endif
	gl_FragColor = vec4(c, 1.0);
}
