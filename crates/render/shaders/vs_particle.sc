$input a_position, i_data0, i_data1
$output v_world, v_corner, v_particle

#include <bgfx_shader.sh>
#include "particle.sh"

// One soft disc per particle, turned to face the camera. The instance is its
// position and diameter, then its linear color and opacity.
void main()
{
	// A strip of four corners, from -1 to 1.
	v_corner = a_position.xy;
	v_world = i_data0.xyz +
		(u_camera_right * v_corner.x + u_camera_up * v_corner.y) * i_data0.w * 0.5;
	v_particle = i_data1;
	gl_Position = mul(u_viewProj, vec4(v_world, 1.0));
}
