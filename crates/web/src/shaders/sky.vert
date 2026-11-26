// One triangle covering the screen, at the far plane.
uniform mat4 u_inverse_view_proj;

out vec3 v_direction;

void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2) * 2.0 - 1.0;
  vec4 near = u_inverse_view_proj * vec4(p, -1.0, 1.0);
  vec4 further = u_inverse_view_proj * vec4(p, 0.0, 1.0);
  v_direction = further.xyz / further.w - near.xyz / near.w;
  gl_Position = vec4(p, 1.0, 1.0);
}
