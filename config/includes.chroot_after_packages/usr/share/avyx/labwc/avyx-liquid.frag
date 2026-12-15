// AVYX Glass: refraction-only material for the compositor (GLSL ES 1.0). Original AVYX code.
//
// Draws one rounded rectangle of clear glass. Inside the rectangle the backdrop is shown as it is (no blur, no tint);
// along the edge band the backdrop is bent like the rim of a thick lens, with a little colour dispersion and a thin
// rim light. The uniforms are the compositor's liquid-shader interface (see labwc-config(5), "SHADERS").
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

varying vec2 v_texcoord;
uniform sampler2D tex;

uniform vec4 uv_box;
uniform vec2 size;
uniform float radius;
uniform float bezel;
uniform float alpha;
uniform float overlay;
uniform float refraction;
uniform float saturation;
uniform float highlight;

const vec2 LIGHT = vec2(-0.5, -0.866);          // light from the top left

float box_distance(vec2 p, vec2 half_size, float r) {
	vec2 q = abs(p) - half_size + r;
	return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
	vec2 half_size = size * 0.5;
	vec2 px = (v_texcoord - uv_box.xy) / uv_box.zw * size;
	vec2 p = px - half_size;
	float r = min(radius, min(half_size.x, half_size.y));
	float d = box_distance(p, half_size, r);              // < 0 inside the glass
	float coverage = clamp(0.5 - d, 0.0, 1.0);
	if (coverage <= 0.0) {
		discard;
	}

	vec2 e = vec2(0.5, 0.0);
	vec2 n = vec2(
		box_distance(p + e.xy, half_size, r) - box_distance(p - e.xy, half_size, r),
		box_distance(p + e.yx, half_size, r) - box_distance(p - e.yx, half_size, r));
	float nl = length(n);
	n = nl > 0.0 ? n / nl : vec2(0.0);                    // outward edge normal

	// the compositor passes a bezel of 18 px; a thin rim keeps the middle of small panels (the dock) undistorted
	float width = max(min(bezel * 0.55, min(half_size.x, half_size.y)), 1.0);
	float x = clamp(-d / width, 0.0, 1.0);                // 0 on the rim, 1 where the lens is flat
	float lens = (1.0 - x) * (1.0 - x);                   // strongest on the rim, none in the middle
	// The glass bends what is BEHIND it. The overlay pass is drawn above a window, where the picture already contains the
	// window's own content (its buttons, its text); bending that would show a copy of it at the rim, so the overlay adds
	// only the rim light and leaves the picture as it is. The pass below the window does the bending of the backdrop.
	float bend = 1.0 - overlay;
	float shift = (refraction - 1.0) * width * lens * bend;   // pixels the backdrop is pulled by
	vec2 offset = -n * shift / size * uv_box.zw;          // look through the rim toward the inside

	float spread = 0.05 * lens * bend;                    // dispersion: red and blue bend a little differently
	vec3 c = vec3(
		texture2D(tex, v_texcoord + offset * (1.0 + spread)).r,
		texture2D(tex, v_texcoord + offset).g,
		texture2D(tex, v_texcoord + offset * (1.0 - spread)).b);

	float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
	c = mix(vec3(l), c, saturation);                      // 1.0 leaves the colours alone

	float facing = max(dot(n, normalize(LIGHT)), 0.0);
	float rim = 1.0 - smoothstep(0.0, 1.5, -d);
	float edge = (1.0 - x) * (1.0 - x) * (1.0 - x);
	c += (rim * mix(0.10, 0.45, facing) + edge * 0.10 * facing) * highlight;

	float band = mix(1.0, 1.0 - smoothstep(0.0, 1.0, x), overlay);
	gl_FragColor = vec4(clamp(c, 0.0, 1.0), 1.0) * coverage * alpha * band;
}
