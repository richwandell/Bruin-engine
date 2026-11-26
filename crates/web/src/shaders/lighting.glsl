// Lighting, shadows and fog shared by the surface fragment shaders.
#define MAX_POINT_LIGHTS 16
#define PI 3.14159265359

in vec3 v_world;

uniform vec3 u_camera_position;
uniform vec3 u_camera_forward;
uniform bool u_orthographic;

uniform vec3 u_sun_direction;
uniform vec3 u_sun_color; // already multiplied by intensity
uniform vec3 u_ambient_sky;
uniform vec3 u_ambient_ground;

uniform int u_point_count;
uniform vec4 u_point_position_range[MAX_POINT_LIGHTS];
uniform vec3 u_point_color[MAX_POINT_LIGHTS];

uniform bool u_shadows;
uniform sampler2DShadow u_shadow_map;
uniform mat4 u_shadow_matrix;
uniform float u_shadow_normal_bias;

uniform bool u_fog;
uniform vec3 u_fog_color; // sRGB
uniform vec2 u_fog_range;

layout(location = 0) out vec4 out_color;
// Linear light that should bloom. Kept only while post-processing.
layout(location = 1) out vec4 out_glow;
uniform float u_bloom_threshold;

vec3 to_srgb(vec3 c) {
  return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}

// Filmic curve fitted by Krzysztof Narkowicz.
vec3 tone_map(vec3 c) {
  return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), 0.0, 1.0);
}

vec3 view_direction() {
  return u_orthographic ? -u_camera_forward : normalize(u_camera_position - v_world);
}

// Cook-Torrance with a GGX distribution. Light intensity 1 makes a white
// surface facing the light come out close to white.
vec3 shade(vec3 n, vec3 v, vec3 l, vec3 radiance, vec3 diffuse, vec3 f0, float roughness) {
  float n_l = max(dot(n, l), 0.0);
  if (n_l <= 0.0) return vec3(0.0);
  vec3 h = normalize(v + l);
  float n_v = max(dot(n, v), 1e-4);
  float n_h = max(dot(n, h), 0.0);
  float v_h = max(dot(v, h), 0.0);

  float a2 = pow(roughness, 4.0);
  float denom = n_h * n_h * (a2 - 1.0) + 1.0;
  float d = a2 / (PI * denom * denom);
  float vis = 0.5 / (n_l * sqrt(n_v * n_v * (1.0 - a2) + a2) +
                     n_v * sqrt(n_l * n_l * (1.0 - a2) + a2));
  vec3 f = f0 + (1.0 - f0) * pow(1.0 - v_h, 5.0);

  return (diffuse * (1.0 - f) + f * d * vis * PI) * radiance * n_l;
}

// The share of the sun that the shadow map lets through.
float mapped_visibility(vec3 n) {
  vec4 clip = u_shadow_matrix * vec4(v_world + n * u_shadow_normal_bias, 1.0);
  vec3 p = clip.xyz / clip.w * 0.5 + 0.5;
  if (any(lessThan(p, vec3(0.0))) || any(greaterThan(p, vec3(1.0)))) return 1.0;

  vec2 texel = 1.0 / vec2(textureSize(u_shadow_map, 0));
  float sum = 0.0;
  for (int x = -1; x <= 1; x++) {
    for (int y = -1; y <= 1; y++) {
      sum += texture(u_shadow_map, vec3(p.xy + vec2(x, y) * texel, p.z - 0.0005));
    }
  }
  // Fade out at the border of the shadowed area instead of cutting off.
  vec2 edge = abs(p.xy - 0.5) * 2.0;
  float fade = smoothstep(0.85, 1.0, max(edge.x, edge.y));
  return mix(sum / 9.0, 1.0, fade);
}

// Rigid geometry is traced when ray tracing is on, and everything else casts
// through the shadow map, so a surface is lit only if both allow it.
float sun_visibility(vec3 n) {
  if (!u_shadows) return 1.0;
  float visible = mapped_visibility(n);
  // Surfaces facing away get no sunlight whatever is in the way.
  if (!u_ray_shadows || visible <= 0.0 || dot(n, u_sun_direction) >= 0.0) return visible;
  // Start just off the surface, so that it does not shadow itself.
  float lift = 0.004 + 0.0004 * distance(v_world, u_camera_position);
  return blocked(v_world + n * lift, -u_sun_direction) ? 0.0 : visible;
}

// Linear light leaving the surface. `geometric` is the normal without any
// normal map, used for the shadow lookup.
vec3 illuminate(vec3 n, vec3 geometric, vec3 diffuse, vec3 f0, float roughness,
                float occlusion) {
  vec3 v = view_direction();
  // Ambient: diffuse from the hemisphere, plus a cheap stand-in for
  // environment reflections so that metals do not turn black.
  vec3 color = diffuse * mix(u_ambient_ground, u_ambient_sky, n.y * 0.5 + 0.5);
  vec3 r = reflect(-v, n);
  vec3 environment = mix(u_ambient_ground, u_ambient_sky, r.y * 0.5 + 0.5);
  vec3 fresnel = f0 + (max(vec3(1.0 - roughness), f0) - f0) *
                          pow(1.0 - max(dot(n, v), 0.0), 5.0);
  color += environment * fresnel * (1.0 - roughness * 0.5);
  color *= occlusion; // only ambient light is occluded

  vec3 sun = u_sun_color * sun_visibility(geometric);
  color += shade(n, v, -u_sun_direction, sun, diffuse, f0, roughness);

  for (int i = 0; i < u_point_count; i++) {
    vec3 to_light = u_point_position_range[i].xyz - v_world;
    float distance = length(to_light);
    float ratio = distance / u_point_position_range[i].w;
    float window = clamp(1.0 - ratio * ratio * ratio * ratio, 0.0, 1.0);
    float attenuation = window * window / (1.0 + distance * distance);
    if (attenuation <= 0.0) continue;
    color += shade(n, v, to_light / max(distance, 1e-4), u_point_color[i] * attenuation,
                   diffuse, f0, roughness);
  }
  return color;
}

// The part of some light that is bright enough to bloom, easing in from the
// threshold.
vec3 bright_part(vec3 light) {
  float peak = max(light.r, max(light.g, light.b));
  return light * max(peak - u_bloom_threshold, 0.0) / max(peak, 1e-4);
}

float fog_amount() {
  if (!u_fog) return 0.0;
  float depth = dot(v_world - u_camera_position, u_camera_forward);
  return smoothstep(u_fog_range.x, u_fog_range.y, depth);
}

// Writes a finished color and what blooms from it, both veiled by the fog. The
// color is blended in sRGB so that fog can match the background exactly.
void write_surface(vec3 color, float alpha, vec3 glow) {
  float fog = fog_amount();
  out_color = vec4(mix(color, u_fog_color, fog), alpha);
  out_glow = vec4(glow * (1.0 - fog), alpha);
}
