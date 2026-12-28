#version 120
/* DRAWBUFFERS:0 */
uniform sampler2D texture; uniform sampler2D lightmap;
varying vec2 uv; varying vec2 light; varying vec4 color; varying vec3 normal; varying float block;
void main() {
	vec4 c = texture2D(texture, uv) * color * vec4(texture2D(lightmap, light).rgb, 1.0);
	if (block == 10.0) c = vec4(0.05, 0.25, 0.35, 0.7);
	gl_FragData[0] = c;
}
