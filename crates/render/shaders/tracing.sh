// Rays against the scene's rigid geometry. The textures hold the arrays of
// `bruin_core::tracing`, whose `occluded` walks them in the same way.
#define MAX_SCENE_VISITS 512
#define MAX_MESH_VISITS 512

SAMPLER2D(s_scene_nodes, 7);
SAMPLER2D(s_scene_instances, 8);
SAMPLER2D(s_mesh_nodes, 9);
SAMPLER2D(s_mesh_triangles, 10);

// Texture units are not values that can be passed about, so each array has its
// own reader.
// Four floats from an array stored in a 2048 wide texture.
vec4 read_scene_nodes(int index)
{
	return texelFetch(s_scene_nodes, ivec2(index & 2047, index >> 11), 0);
}
vec4 read_scene_instances(int index)
{
	return texelFetch(s_scene_instances, ivec2(index & 2047, index >> 11), 0);
}
vec4 read_mesh_nodes(int index)
{
	return texelFetch(s_mesh_nodes, ivec2(index & 2047, index >> 11), 0);
}
vec4 read_mesh_triangles(int index)
{
	return texelFetch(s_mesh_triangles, ivec2(index & 2047, index >> 11), 0);
}

// Reciprocals that stay finite for rays along an axis.
vec3 reciprocal(vec3 d) {
  vec3 sign_of = step(vec3_splat(0.0), d) * 2.0 - 1.0;
  return sign_of / max(abs(d), vec3_splat(1e-12));
}

bool hits_box(vec3 origin, vec3 inverse_direction, vec3 low, vec3 high) {
  vec3 a = (low - origin) * inverse_direction;
  vec3 b = (high - origin) * inverse_direction;
  vec3 first = min(a, b);
  vec3 last = max(a, b);
  float enter = max(max(first.x, first.y), max(first.z, 0.0));
  float leave = min(min(last.x, last.y), last.z);
  return enter <= leave + 1e-4;
}

// Möller–Trumbore, hitting both sides.
bool hits_triangle(vec3 origin, vec3 direction, int index) {
  vec3 corner = read_mesh_triangles(index * 3).xyz;
  vec3 e1 = read_mesh_triangles(index * 3 + 1).xyz;
  vec3 e2 = read_mesh_triangles(index * 3 + 2).xyz;
  vec3 p = cross(direction, e2);
  float det = dot(e1, p);
  if (abs(det) < 1e-12) return false;
  float inverse_det = 1.0 / det;
  vec3 s = origin - corner;
  float u = dot(s, p) * inverse_det;
  if (u < -1e-5 || u > 1.00001) return false;
  vec3 q = cross(s, e1);
  float v = dot(direction, q) * inverse_det;
  if (v < -1e-5 || u + v > 1.00001) return false;
  return dot(e2, q) * inverse_det >= 0.0;
}

bool mesh_blocks(vec3 origin, vec3 direction, int node, int end) {
  vec3 inverse_direction = reciprocal(direction);
  for (int visit = 0; visit < MAX_MESH_VISITS && node < end; visit++) {
    vec4 low = read_mesh_nodes(node * 2);
    vec4 high = read_mesh_nodes(node * 2 + 1);
    if (!hits_box(origin, inverse_direction, low.xyz, high.xyz)) {
      node = int(low.w);
      continue;
    }
    int leaf = int(high.w);
    if (leaf == 0) {
      node++;
      continue;
    }
    for (int i = 0; i < (leaf & 7); i++) {
      if (hits_triangle(origin, direction, (leaf >> 3) + i)) return true;
    }
    node = int(low.w);
  }
  return false;
}

// Whether anything is in the way of a ray.
bool blocked(vec3 origin, vec3 direction) {
  vec3 inverse_direction = reciprocal(direction);
  int node = 0;
  for (int visit = 0; visit < MAX_SCENE_VISITS && node < u_trace_end; visit++) {
    vec4 low = read_scene_nodes(node * 2);
    vec4 high = read_scene_nodes(node * 2 + 1);
    if (!hits_box(origin, inverse_direction, low.xyz, high.xyz)) {
      node = int(low.w);
      continue;
    }
    int leaf = int(high.w);
    if (leaf == 0) {
      node++;
      continue;
    }
    for (int i = 0; i < (leaf & 7); i++) {
      int at = ((leaf >> 3) + i) * 4;
      vec4 x = read_scene_instances(at);
      vec4 y = read_scene_instances(at + 1);
      vec4 z = read_scene_instances(at + 2);
      vec4 range = read_scene_instances(at + 3);
      // The ray in the mesh's own space.
      vec4 o = vec4(origin, 1.0);
      vec3 local = vec3(dot(x, o), dot(y, o), dot(z, o));
      vec3 along = vec3(dot(x.xyz, direction), dot(y.xyz, direction), dot(z.xyz, direction));
      if (mesh_blocks(local, along, int(range.x), int(range.y))) return true;
    }
    node = int(low.w);
  }
  return false;
}
