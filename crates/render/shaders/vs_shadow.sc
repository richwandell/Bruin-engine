$input a_position, a_normal, a_texcoord0, a_color0, a_indices, a_weight, i_data0, i_data1, i_data2, i_data3, i_data4
$output v_uv, v_alpha

#include <bgfx_shader.sh>
#include "frame.sh"
#include "material.sh"
#include "noise.sh"
#include "mesh.sh"

void main()
{
	vec4 c0 = i_data0;
	vec4 c1 = i_data1;
	vec4 c2 = i_data2;
	vec4 c3 = i_data3;
	skin(i_data4.x, a_indices, a_weight, c0, c1, c2, c3);
	vec3 position = a_position;
	vec3 normal = a_normal;
	apply_morphs(int(gl_VertexID), i_data4.xyz, position, normal);
	vec3 world = c0.xyz * position.x + c1.xyz * position.y + c2.xyz * position.z + c3.xyz;
	float gust;
	world = apply_wind(world, a_color0.a, gust);
	v_uv = a_texcoord0 * u_uv_scale;
	v_alpha = u_sway > 0.0 ? 1.0 : a_color0.a;
	gl_Position = mul(u_viewProj, vec4(world, 1.0));
}
