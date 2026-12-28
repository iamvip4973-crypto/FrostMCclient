#version 120
#include "/lib/settings.glsl"
/*
const int colortex1Format = RGBA16F;
*/
varying vec2 uv;
uniform sampler2D colortex0, colortex1, colortex2, depthtex0, shadowtex1;
uniform mat4 gbufferProjectionInverse, gbufferModelViewInverse, shadowModelView, shadowProjection;
uniform vec3 shadowLightPosition, fogColor;
uniform float far;
/* DRAWBUFFERS:0 */
void main() {
	vec3 c = texture2D(colortex0, uv).rgb;
	float depth = texture2D(depthtex0, uv).x;
	if (depth < 1.0) {
		vec4 p = gbufferProjectionInverse * vec4(vec3(uv, depth) * 2.0 - 1.0, 1.0);
		p /= p.w;
		vec4 data = texture2D(colortex1, uv);
		vec3 normal = normalize(texture2D(colortex2, uv).xyz * 2.0 - 1.0);
		vec4 world = gbufferModelViewInverse * p;
		vec3 s = (shadowProjection * shadowModelView * world).xyz * 0.5 + 0.5;
		float seen = 1.0;
		if (all(lessThan(abs(s - 0.5), vec3(0.5)))) seen = texture2D(shadowtex1, s.xy).x < s.z - 0.0008 ? 0.0 : 1.0;
		float sun = max(dot(normal, normalize(shadowLightPosition)), 0.0) * seen * data.y;
		c *= SHADOW_LIGHT * data.y + sun * vec3(1.0, 0.9, 0.75) + data.x * data.x * vec3(1.0, 0.7, 0.4) + data.z;
		c = mix(c, fogColor, smoothstep(far * 0.7, far, length(p.xyz)));
	}
	gl_FragData[0] = vec4(c, 1.0);
}
