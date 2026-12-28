#version 120
/* DRAWBUFFERS:012 */
uniform sampler2D texture;
varying vec2 uv; varying vec2 light; varying vec4 color; varying vec3 normal; varying float block;
uniform vec4 entityColor;
void main() {
	vec4 c = texture2D(texture, uv) * color;
	c.rgb = mix(c.rgb, entityColor.rgb, entityColor.a);
	gl_FragData[0] = c;
	gl_FragData[1] = vec4(light, block == 30.0 ? 1.0 : 0.0, 1.0);
	gl_FragData[2] = vec4(normal * 0.5 + 0.5, 1.0);
}
