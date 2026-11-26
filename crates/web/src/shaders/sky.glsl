// The sky as seen along a direction, shared by the sky itself and reflections
// in water. All colors are sRGB.
uniform vec3 u_sky_top;
uniform vec3 u_sky_horizon;
uniform float u_clouds;
uniform vec4 u_wind;

float cloud_noise(vec2 p) {
  float sum = 0.0;
  float amplitude = 0.5;
  for (int octave = 0; octave < 4; octave++) {
    sum += amplitude * noise(p);
    p = p * 2.17 + vec2(11.3, 7.7);
    amplitude *= 0.5;
  }
  return sum / 0.9375;
}

vec3 sky_color(vec3 direction, vec3 to_sun, vec3 sun_color) {
  vec3 color = mix(u_sky_horizon, u_sky_top, pow(clamp(direction.y, 0.0, 1.0), 0.6));
  if (u_clouds > 0.0 && direction.y > 0.0) {
    // Clouds lie on a flat layer overhead and drift with the wind.
    vec2 p = direction.xz / (direction.y + 0.16) * 1.5 -
             u_wind.xy * u_wind.w * 0.012 * (0.4 + u_wind.z);
    float density = cloud_noise(p);
    float edge = 0.78 - u_clouds * 0.42;
    float cover = smoothstep(edge, edge + 0.22, density);
    vec3 cloud = mix(vec3(0.84, 0.87, 0.94), vec3(1.0),
                     smoothstep(edge + 0.05, edge + 0.35, density));
    color = mix(color, cloud, cover * smoothstep(0.0, 0.18, direction.y));
  }
  float toward = max(dot(direction, to_sun), 0.0);
  return color + sun_color * (pow(toward, 1400.0) * 1.2 + pow(toward, 24.0) * 0.12);
}
