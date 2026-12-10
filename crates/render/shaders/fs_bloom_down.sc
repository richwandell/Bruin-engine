$input v_uv

#include <bgfx_shader.sh>
#include "post.sh"

// Halves the glow, averaging a neighborhood so that small lights do not flicker.
void main()
{
	vec2 texel = u_post[0].xy;
	vec3 sum = texture2D(s_source, v_uv).rgb * 4.0;
	sum += texture2D(s_source, v_uv + texel * vec2(-1.0, -1.0)).rgb;
	sum += texture2D(s_source, v_uv + texel * vec2(1.0, -1.0)).rgb;
	sum += texture2D(s_source, v_uv + texel * vec2(-1.0, 1.0)).rgb;
	sum += texture2D(s_source, v_uv + texel * vec2(1.0, 1.0)).rgb;
	// A limit, so that one extreme pixel cannot flood the screen.
	gl_FragColor = vec4(min(sum / 8.0, vec3_splat(64.0)), 1.0);
}
