$input v_uv

#include <bgfx_shader.sh>
#include "post.sh"

SAMPLER2D(s_bloom, 1); // linear; the source is the scene, sRGB

#define u_strength u_post[0].z
#define u_saturation u_post[0].w
#define u_contrast u_post[1].x
#define u_vignette u_post[1].y

vec3 to_linear(vec3 c)
{
	return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3_splat(2.4)), step(vec3_splat(0.04045), c));
}

vec3 to_srgb(vec3 c)
{
	return mix(c * 12.92, 1.055 * pow(c, vec3_splat(1.0 / 2.4)) - 0.055, step(vec3_splat(0.0031308), c));
}

// Noise of one step of the output, which hides banding in soft glows.
float dither(vec2 pixel)
{
	return (fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
}

// Adds the bloom to the finished scene and grades the result. With no bloom and
// neutral grading the scene passes through unchanged.
void main()
{
	vec3 color = texture2D(s_source, v_uv).rgb;
	vec3 glow = texture2D(s_bloom, v_uv).rgb * u_strength;
	if (max(glow.r, max(glow.g, glow.b)) > 0.0005)
	{
		// Added like light on film: it brightens toward white without clipping.
		vec3 light = to_linear(color);
		light += (vec3_splat(1.0) - exp(-glow)) * (vec3_splat(1.0) - light);
		color = to_srgb(light) + vec3_splat(dither(gl_FragCoord.xy));
	}
	float luma = dot(color, vec3(0.2126, 0.7152, 0.0722));
	color = mix(vec3_splat(luma), color, u_saturation);
	color = (color - 0.5) * u_contrast + 0.5;
	vec2 from_middle = v_uv - 0.5;
	color *= 1.0 - u_vignette * smoothstep(0.1, 0.5, dot(from_middle, from_middle));
	gl_FragColor = vec4(color, 1.0);
}
