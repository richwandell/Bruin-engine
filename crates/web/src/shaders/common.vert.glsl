// Shared by the mesh and shadow vertex shaders: attributes, morph targets,
// skinning and wind. Joint matrices are stored four texels each in a 1024 wide
// float texture.
precision highp int;

layout(location = 0) in vec3 a_position;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in vec2 a_uv;
layout(location = 3) in mat4 a_model; // per instance, locations 3..6
layout(location = 7) in vec4 a_color; // constant white for meshes without colors
layout(location = 8) in vec4 a_joints;
layout(location = 9) in vec4 a_weights;
// Per instance: the first joint (negative if rigid), then the first morph pair
// and how many there are.
layout(location = 10) in vec3 a_deform;

uniform highp sampler2D u_joints;
// One layer for each target of the mesh: for each vertex, a texel for what it
// adds to the position and one for the normal, 1024 texels to a row.
uniform highp sampler2DArray u_morph_deltas;
// A target and its weight in each texel, 1024 to a row.
uniform highp sampler2D u_morph_pairs;
uniform vec4 u_wind; // direction x and z, strength, time
uniform vec4 u_interactor; // position and radius
uniform float u_sway;

mat4 joint_matrix(int index) {
  int texel = index * 4;
  ivec2 at = ivec2(texel % 1024, texel / 1024);
  return mat4(texelFetch(u_joints, at, 0), texelFetch(u_joints, at + ivec2(1, 0), 0),
              texelFetch(u_joints, at + ivec2(2, 0), 0),
              texelFetch(u_joints, at + ivec2(3, 0), 0));
}

// Moves a vertex, still in mesh space, by the morph targets in use.
void apply_morphs(inout vec3 position, inout vec3 normal) {
  int first = int(a_deform.y);
  int count = int(a_deform.z);
  int texel = gl_VertexID * 2;
  ivec2 at = ivec2(texel % 1024, texel / 1024);
  for (int i = first; i < first + count; i++) {
    vec2 pair = texelFetch(u_morph_pairs, ivec2(i % 1024, i / 1024), 0).xy;
    ivec3 delta = ivec3(at, int(pair.x));
    position += pair.y * texelFetch(u_morph_deltas, delta, 0).xyz;
    normal += pair.y * texelFetch(u_morph_deltas, delta + ivec3(1, 0, 0), 0).xyz;
  }
}

// The transform from mesh space to world space for this vertex.
mat4 model_matrix() {
  if (a_deform.x < 0.0) return a_model;
  ivec4 index = ivec4(a_joints) + int(a_deform.x);
  mat4 blended = a_weights.x * joint_matrix(index.x);
  // Most vertices have only one or two influences.
  if (a_weights.y > 0.0) blended += a_weights.y * joint_matrix(index.y);
  if (a_weights.z > 0.0) blended += a_weights.z * joint_matrix(index.z);
  if (a_weights.w > 0.0) blended += a_weights.w * joint_matrix(index.w);
  return blended;
}

// Bends a foliage vertex in the wind. `weight` is 0 where it is rooted. Gusts
// are patches of stronger wind that travel downwind.
vec3 apply_wind(vec3 world, float weight, out float gust) {
  gust = 0.0;
  if (u_sway <= 0.0 || weight <= 0.0) return world;
  vec2 downwind = u_wind.xy;
  float time = u_wind.w;
  vec2 drift = downwind * time * (2.0 + 4.0 * u_wind.z);
  float patches = noise((world.xz - drift) * 0.11);
  float along = dot(world.xz, downwind);
  float flutter = sin(time * 3.1 + along * 1.3 + world.x * 2.3 + world.z * 1.9);
  gust = patches * patches * weight;
  float bend = u_wind.z * (0.15 + 1.15 * patches * patches + 0.16 * flutter) * u_sway * weight;
  world.xz += downwind * bend;
  world.y -= min(bend * bend * 0.5, abs(bend) * 0.6);

  // Part around whatever is walking through.
  float radius = u_interactor.w;
  if (radius > 0.0 && abs(world.y - u_interactor.y) < radius * 1.6) {
    vec2 away = world.xz - u_interactor.xz;
    float distance = length(away);
    float press = clamp(1.0 - distance / radius, 0.0, 1.0) * min(weight * 1.5, 1.0);
    world.xz += away / max(distance, 1e-3) * press * radius * 0.65;
    world.y -= press * 0.22;
  }
  return world;
}
