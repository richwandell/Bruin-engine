in vec3 v_direction;

uniform vec3 u_sun_direction;
uniform vec3 u_sun_disc; // sRGB

out vec4 out_color;

void main() {
  out_color = vec4(sky_color(normalize(v_direction), -u_sun_direction, u_sun_disc), 1.0);
}
