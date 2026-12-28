#version 120
varying vec2 uv;
uniform sampler2D colortex0;
const bool colortex0MipmapEnabled = true;
/* DRAWBUFFERS:0 */
void main() {
	vec3 c = texture2D(colortex0, uv).rgb;
	gl_FragData[0] = vec4(c + 0.12 * texture2D(colortex0, uv, 4.0).rgb, 1.0);
}
