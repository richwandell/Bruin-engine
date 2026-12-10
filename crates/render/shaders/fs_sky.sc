$input v_direction

#include <bgfx_shader.sh>
#include "frame.sh"
#include "noise.sh"
#include "sky.sh"

void main()
{
	vec3 direction = normalize(v_direction);
	gl_FragData[0] = vec4(sky_color(direction, -u_sun_direction, u_sun_disc), 1.0);
	float disc = pow(max(dot(direction, -u_sun_direction), 0.0), 1400.0);
	gl_FragData[1] = vec4(u_sun_disc * disc * 6.0, 1.0);
}
