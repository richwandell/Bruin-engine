$input v_world, v_corner, v_particle

#include <bgfx_shader.sh>
#include "frame.sh"
#include "particle.sh"
#include "noise.sh"
#include "tracing.sh"
#include "lighting.sh"

void main()
{
	float alpha = v_particle.a * (1.0 - smoothstep(0.35, 1.0, length(v_corner)));
	if (alpha < 0.004) discard;
	vec3 color = to_srgb(tone_map(v_particle.rgb));
	vec3 glow = v_particle.rgb * u_glow;
	if (u_additive)
	{
		// Light fades into fog rather than taking its color.
		float unveiled = 1.0 - fog_amount(v_world);
		gl_FragData[0] = vec4(color * unveiled, alpha);
		gl_FragData[1] = vec4(glow * unveiled, alpha);
	}
	else
	{
		write_surface(v_world, color, alpha, glow);
	}
}
