$input a_position, a_color0, i_data0, i_data1, i_data2, i_data3
$output v_world, v_normal, v_depth, v_crest

#include <bgfx_shader.sh>
#include "material.sh"

// Gerstner waves, matching `bruin_core::water`. Vertex red holds the depth of
// the water divided by 8; waves die down in the shallows.
void main() {
  vec3 world = i_data0.xyz * a_position.x + i_data1.xyz * a_position.y +
    i_data2.xyz * a_position.z + i_data3.xyz;
  v_depth = a_color0.r * 8.0;
  float calm = clamp(v_depth / 1.5, 0.08, 1.0);

  vec3 offset = vec3_splat(0.0);
  vec3 normal = vec3(0.0, 1.0, 0.0);
  float total = 1e-4;
  for (int i = 0; i < 4; i++) {
    vec4 wave = u_material[MATERIAL_WAVES + i];
    vec2 d = wave.xy;
    float k = wave.z;
    float a = wave.w * calm;
    float angle = k * dot(d, world.xz) - u_wave_phase[i];
    float s = sin(angle);
    float c = cos(angle);
    offset += vec3(d.x * a * 0.6 * c, a * s, d.y * a * 0.6 * c);
    normal -= vec3(d.x * k * a * c, 0.6 * k * a * s, d.y * k * a * c);
    total += wave.w;
  }
  world += offset;
  v_crest = offset.y / total;
  v_world = world;
  v_normal = normal;
  gl_Position = mul(u_viewProj, vec4(world, 1.0));
}
