$input a_position
$output v_direction

#include <bgfx_shader.sh>

// One triangle covering the screen, at the far plane.
void main()
{
	vec2 p = a_position.xy;
	vec4 near_point = mul(u_invViewProj, vec4(p, 0.0, 1.0));
	vec4 further = mul(u_invViewProj, vec4(p, 0.5, 1.0));
	v_direction = further.xyz / further.w - near_point.xyz / near_point.w;
	gl_Position = vec4(p, 1.0, 1.0);
}
