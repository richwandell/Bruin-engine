// One soft disc per particle, turned to face the camera.
layout(location = 0) in vec4 a_center; // position and diameter
layout(location = 1) in vec4 a_particle; // linear color and opacity

uniform mat4 u_view_proj;
uniform vec3 u_camera_right;
uniform vec3 u_camera_up;

out vec3 v_world;
out vec2 v_corner;
out vec4 v_particle;

void main() {
  // A strip of four corners, from -1 to 1.
  v_corner = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 2.0 - 1.0;
  v_world = a_center.xyz +
            (u_camera_right * v_corner.x + u_camera_up * v_corner.y) * a_center.w * 0.5;
  v_particle = a_particle;
  gl_Position = u_view_proj * vec4(v_world, 1.0);
}
