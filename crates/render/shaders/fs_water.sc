$input v_world, v_normal, v_depth, v_crest

#include <bgfx_shader.sh>
#include "frame.sh"
#include "material.sh"
#include "noise.sh"
#include "sky.sh"
#include "tracing.sh"
#include "lighting.sh"

// Slope of small ripples blown along by the wind.
vec2 ripple(vec2 p) {
  float e = 0.12;
  float here = noise(p);
  return vec2(noise(p + vec2(e, 0.0)) - here, noise(p + vec2(0.0, e)) - here) / e;
}

void main() {
  vec2 drift = u_wind.xy * u_wind.w * (0.5 + u_wind.z);
  vec2 slope = ripple(v_world.xz * 0.85 - drift * 0.9) * 0.6 +
               ripple(v_world.xz * 2.3 - drift.yx * vec2(-0.7, 0.7) - drift * 1.4) * 0.4;
  // Ripples flatten with distance, where they would only alias.
  float closeness = 1.0 / (1.0 + distance(v_world, u_camera_position) * 0.025);
  vec3 n = normalize(normalize(v_normal) +
                     vec3(-slope.x, 0.0, -slope.y) * (0.08 + 0.2 * u_wind.z) * closeness);

  vec3 v = view_direction(v_world);
  vec3 to_sun = -u_sun_direction;
  float visibility = sun_visibility(v_world, vec3(0.0, 1.0, 0.0));
  float n_v = max(dot(n, v), 0.0);
  float fresnel = 0.02 + 0.98 * pow(1.0 - n_v, 5.0);

  vec3 body = mix(u_shallow, u_deep, smoothstep(0.2, 4.5, v_depth));
  vec3 light = mix(u_ambient_ground, u_ambient_sky, 0.8) +
               u_sun_color * max(dot(n, to_sun), 0.0) * visibility;
  vec3 color = to_srgb(tone_map(body * light));

  vec3 mirrored = reflect(-v, n);
  mirrored.y = abs(mirrored.y);
  vec3 reflection = sky_color(mirrored, to_sun, vec3_splat(0.0));
  color = mix(color, reflection, clamp(fresnel, 0.0, 0.85));

  // Glitter where ripples catch the sun.
  float glint = pow(max(dot(mirrored, to_sun), 0.0), 260.0);
  color += to_srgb(min(u_sun_color, vec3_splat(1.0))) * glint * visibility * 1.4;

  // Foam laps at the shore and tips the biggest crests.
  float churn = noise(v_world.xz * 2.1 - drift * 1.1) * 0.6 +
                noise(v_world.xz * 5.3 + drift * 0.7) * 0.4;
  float shore = 1.0 - smoothstep(0.0, 0.9, v_depth);
  float lap = 0.5 + 0.5 * sin(v_depth * 11.0 - u_wind.w * 2.2 + churn * 3.0);
  float foam = smoothstep(0.62, 0.9, shore * (0.55 + 0.45 * lap) + churn * 0.38 * shore);
  foam = max(foam, smoothstep(0.52, 0.8, v_crest + (churn - 0.5) * 0.5) * u_wind.z * 0.55);
  foam *= u_foam;
  vec3 froth = to_srgb(tone_map(vec3_splat(0.75) * light));
  color = mix(color, froth, foam);

  float alpha = mix(0.35, 0.93, smoothstep(0.0, 2.6, v_depth));
  alpha = max(max(alpha, fresnel), foam);
  alpha *= smoothstep(0.0, 0.06, v_depth + foam * 0.05);
  // The sun's glitter is far brighter than the screen can show.
  vec3 sparkle = u_sun_color * glint * visibility * 5.0 * (1.0 - foam);
  write_surface(v_world, color, alpha, sparkle);
}
