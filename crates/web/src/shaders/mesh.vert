uniform mat4 u_view_proj;
uniform vec2 u_uv_scale;

out vec3 v_world;
out vec3 v_normal;
out vec2 v_uv;
out vec4 v_color;
out float v_gust;

void main() {
  mat4 model = model_matrix();
  vec3 position = a_position;
  vec3 normal = a_normal;
  apply_morphs(position, normal);
  vec4 world = model * vec4(position, 1.0);
  world.xyz = apply_wind(world.xyz, a_color.a, v_gust);

  // The cofactor matrix transforms normals correctly under non-uniform scale
  // without needing an inverse. Its sign flips for mirrored transforms.
  mat3 m = mat3(model);
  mat3 cofactor = mat3(cross(m[1], m[2]), cross(m[2], m[0]), cross(m[0], m[1]));
  float handedness = dot(m[0], cofactor[0]) < 0.0 ? -1.0 : 1.0;
  v_normal = cofactor * normal * handedness;

  v_world = world.xyz;
  v_uv = a_uv * u_uv_scale;
  // Foliage uses vertex alpha as its wind weight, not as opacity.
  v_color = u_sway > 0.0 ? vec4(a_color.rgb, 1.0) : a_color;
  gl_Position = u_view_proj * world;
}
