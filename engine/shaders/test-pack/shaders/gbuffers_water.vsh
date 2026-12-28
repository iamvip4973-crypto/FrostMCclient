#version 120
attribute vec4 mc_Entity;
attribute vec4 at_tangent;
varying vec2 uv; varying vec2 light; varying vec4 color; varying vec3 normal; varying float block;
void main() {
	gl_Position = ftransform();
	uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy;
	light = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy;
	color = gl_Color;
	normal = normalize(gl_NormalMatrix * gl_Normal);
	block = mc_Entity.x;
}
