$input v_uv

#include <bgfx_shader.sh>
#include "post.sh"

// Spreads a smaller level of the glow, to be added to the next larger one.
void main()
{
	vec2 texel = u_post[0].xy;
	vec3 sum = vec3_splat(0.0);
	for (int x = -1; x <= 1; x++)
	{
		for (int y = -1; y <= 1; y++)
		{
			float weight = (2.0 - abs(float(x))) * (2.0 - abs(float(y)));
			sum += texture2D(s_source, v_uv + texel * vec2(float(x), float(y))).rgb * weight;
		}
	}
	gl_FragColor = vec4(sum / 16.0, 1.0);
}
