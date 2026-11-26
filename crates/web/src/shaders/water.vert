// Gerstner waves, matching `engine_core::water`. Vertex red holds the depth of
// the water divided by 8; waves die down in the shallows.
layout(location = 0) in vec3 a_position;
layout(location = 3) in mat4 a_model;
layout(location = 7) in vec4 a_color;

uniform mat4 u_view_proj;
uniform vec4 u_waves[4]; // direction x and z, radians per unit, amplitude
uniform vec4 u_wave_phase;

out vec3 v_world;
out vec3 v_normal;
out float v_depth;
out float v_crest;

void main() {
  vec4 world = a_model * vec4(a_position, 1.0);
  v_depth = a_color.r * 8.0;
  float calm = clamp(v_depth / 1.5, 0.08, 1.0);

  vec3 offset = vec3(0.0);
  vec3 normal = vec3(0.0, 1.0, 0.0);
  float total = 1e-4;
  for (int i = 0; i < 4; i++) {
    vec2 d = u_waves[i].xy;
    float k = u_waves[i].z;
    float a = u_waves[i].w * calm;
    float angle = k * dot(d, world.xz) - u_wave_phase[i];
    float s = sin(angle);
    float c = cos(angle);
    offset += vec3(d.x * a * 0.6 * c, a * s, d.y * a * 0.6 * c);
    normal -= vec3(d.x * k * a * c, 0.6 * k * a * s, d.y * k * a * c);
    total += u_waves[i].w;
  }
  world.xyz += offset;
  v_crest = offset.y / total;
  v_world = world.xyz;
  v_normal = normal;
  gl_Position = u_view_proj * world;
}
