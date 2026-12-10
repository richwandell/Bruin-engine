$input v_uv, v_alpha

#include <bgfx_shader.sh>
#include "material.sh"

SAMPLER2D(s_texture, 0);

// Depth only, but cut-out materials must cast cut-out shadows.
void main()
{
	if (u_alpha_cutoff > 0.0 &&
		u_color.a * v_alpha * texture2D(s_texture, v_uv).a < u_alpha_cutoff)
	{
		discard;
	}
	// Pushed away from the sun, more on steep faces, against shadow acne. This
	// is WebGL's polygonOffset(2.0, 4.0), which bgfx cannot ask for.
	float slope = max(abs(dFdx(gl_FragCoord.z)), abs(dFdy(gl_FragCoord.z)));
	gl_FragDepth = gl_FragCoord.z + 2.0 * slope + 4.0 / 16777216.0;
	gl_FragColor = vec4_splat(0.0);
}
