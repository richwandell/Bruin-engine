// Shared by the mesh and shadow vertex shaders: morph targets, skinning and
// wind. Matrices are handled as their four columns, which means the same in
// every shading language. Joint matrices are stored four texels each in a 1024
// wide float texture.
SAMPLER2D(s_joints, 6);
// One layer for each target of the mesh: for each vertex, a texel for what it
// adds to the position and one for the normal, 1024 texels to a row.
SAMPLER2DARRAY(s_morph_deltas, 14);
// A target and its weight in each texel, 1024 to a row.
SAMPLER2D(s_morph_pairs, 15);

// Moves a vertex, still in mesh space, by the morph targets in use.
void apply_morphs(int vertex, vec3 deform, inout vec3 position, inout vec3 normal)
{
	int first = int(deform.y);
	int count = int(deform.z);
	int texel = vertex * 2;
	ivec2 at = ivec2(texel % 1024, texel / 1024);
	for (int i = first; i < first + count; i++)
	{
		vec2 pair = texelFetch(s_morph_pairs, ivec2(i % 1024, i / 1024), 0).xy;
		ivec3 delta = ivec3(at.x, at.y, int(pair.x));
		position += pair.y * texelFetch(s_morph_deltas, delta, 0).xyz;
		normal += pair.y * texelFetch(s_morph_deltas, delta + ivec3(1, 0, 0), 0).xyz;
	}
}

void add_joint(int index, float weight, inout vec4 c0, inout vec4 c1, inout vec4 c2, inout vec4 c3)
{
	int texel = index * 4;
	ivec2 at = ivec2(texel % 1024, texel / 1024);
	c0 += weight * texelFetch(s_joints, at, 0);
	c1 += weight * texelFetch(s_joints, at + ivec2(1, 0), 0);
	c2 += weight * texelFetch(s_joints, at + ivec2(2, 0), 0);
	c3 += weight * texelFetch(s_joints, at + ivec2(3, 0), 0);
}

// Turns the instance's transform into this vertex's, if it has a skeleton.
void skin(float first, vec4 joints, vec4 weights, inout vec4 c0, inout vec4 c1, inout vec4 c2, inout vec4 c3)
{
	if (first < 0.0) return;
	c0 = vec4_splat(0.0);
	c1 = vec4_splat(0.0);
	c2 = vec4_splat(0.0);
	c3 = vec4_splat(0.0);
	int base = int(first);
	add_joint(base + int(joints.x), weights.x, c0, c1, c2, c3);
	// Most vertices have only one or two influences.
	if (weights.y > 0.0) add_joint(base + int(joints.y), weights.y, c0, c1, c2, c3);
	if (weights.z > 0.0) add_joint(base + int(joints.z), weights.z, c0, c1, c2, c3);
	if (weights.w > 0.0) add_joint(base + int(joints.w), weights.w, c0, c1, c2, c3);
}

// Bends a foliage vertex in the wind. `weight` is 0 where it is rooted. Gusts
// are patches of stronger wind that travel downwind.
vec3 apply_wind(vec3 world, float weight, out float gust)
{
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
	if (radius > 0.0 && abs(world.y - u_interactor.y) < radius * 1.6)
	{
		vec2 away = world.xz - u_interactor.xz;
		float reach = length(away);
		float press = clamp(1.0 - reach / radius, 0.0, 1.0) * min(weight * 1.5, 1.0);
		world.xz += away / max(reach, 1e-3) * press * radius * 0.65;
		world.y -= press * 0.22;
	}
	return world;
}
