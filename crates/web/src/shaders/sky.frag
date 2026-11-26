in vec3 v_direction;

uniform vec3 u_sun_direction;
uniform vec3 u_sun_disc; // sRGB

layout(location = 0) out vec4 out_color;
layout(location = 1) out vec4 out_glow;

void main() {
  vec3 direction = normalize(v_direction);
  out_color = vec4(sky_color(direction, -u_sun_direction, u_sun_disc), 1.0);
  float disc = pow(max(dot(direction, -u_sun_direction), 0.0), 1400.0);
  out_glow = vec4(u_sun_disc * disc * 6.0, 1.0);
}
