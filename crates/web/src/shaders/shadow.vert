uniform mat4 u_view_proj;
uniform vec2 u_uv_scale;

out vec2 v_uv;
out float v_alpha;

void main() {
  vec3 position = a_position;
  vec3 normal = a_normal;
  apply_morphs(position, normal);
  vec4 world = model_matrix() * vec4(position, 1.0);
  float gust;
  world.xyz = apply_wind(world.xyz, a_color.a, gust);
  v_uv = a_uv * u_uv_scale;
  v_alpha = u_sway > 0.0 ? 1.0 : a_color.a;
  gl_Position = u_view_proj * world;
}
