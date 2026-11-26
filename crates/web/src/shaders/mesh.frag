in vec3 v_normal;
in vec2 v_uv;
in vec4 v_color;
in float v_gust;

uniform vec4 u_color;
uniform vec3 u_emissive;
uniform float u_metallic;
uniform float u_roughness;
uniform bool u_unlit;
uniform float u_alpha_cutoff;
uniform float u_sway;
uniform float u_fade_distance;
uniform vec4 u_interactor; // position and radius

// Color maps are sRGB textures, so their samples arrive linear. Unused maps are
// bound to plain white.
uniform sampler2D u_texture;
uniform sampler2D u_metallic_roughness_map;
uniform sampler2D u_normal_map;
uniform sampler2D u_occlusion_map;
uniform sampler2D u_emissive_map;
uniform bool u_has_normal_map;
uniform float u_normal_scale;
uniform float u_occlusion_strength;

// An ordered 4x4 pattern, which dissolves evenly where noise looks speckled.
float pattern(vec2 pixel) {
  ivec2 p = ivec2(pixel) & 3;
  int order[16] = int[](0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);
  return (float(order[p.y * 4 + p.x]) + 0.5) / 16.0;
}

// How much of a piece of foliage to keep. It dissolves when right in front of
// the camera, and leaves overhead that would hide the player make way.
float foliage_opacity() {
  float keep = smoothstep(1.6, 2.6, distance(v_world, u_camera_position));
  if (u_interactor.w > 0.0 && v_world.y > u_interactor.y + 1.1) {
    vec3 sight = u_interactor.xyz - u_camera_position;
    float along = dot(v_world - u_camera_position, sight) / max(dot(sight, sight), 1e-4);
    if (along > 0.0 && along < 0.95) {
      float aside = distance(v_world, u_camera_position + sight * along);
      // A narrow edge, so that most leaves are either solid or gone.
      keep = min(keep, smoothstep(1.15, 1.5, aside));
    }
  }
  return keep;
}

// Builds the tangent frame from screen space derivatives, so that meshes need
// no tangent attribute. `n` must face the viewer.
vec3 apply_normal_map(vec3 n) {
  vec3 dp1 = dFdx(v_world);
  vec3 dp2 = dFdy(v_world);
  vec2 duv1 = dFdx(v_uv);
  vec2 duv2 = dFdy(v_uv);
  vec3 sampled = texture(u_normal_map, v_uv).xyz * 2.0 - 1.0;
  sampled.xy *= u_normal_scale;

  vec3 p2 = cross(dp2, n);
  vec3 p1 = cross(n, dp1);
  vec3 tangent = p2 * duv1.x + p1 * duv2.x;
  vec3 bitangent = p2 * duv1.y + p1 * duv2.y;
  float longest = max(dot(tangent, tangent), dot(bitangent, bitangent));
  if (longest <= 0.0) return n; // the mesh has no usable UVs
  float scale = inversesqrt(longest);
  // As in glTF, +Y in the map points toward v = 0, the top of the texture.
  return normalize(tangent * scale * sampled.x - bitangent * scale * sampled.y +
                   n * sampled.z);
}

void main() {
  vec4 base = u_color * v_color * texture(u_texture, v_uv);
  vec3 emissive = u_emissive * texture(u_emissive_map, v_uv).rgb;

  // Everything using derivatives comes before the discards below.
  vec3 geometric = normalize(v_normal);
  // Both sides of a blade of grass are lit like the ground it grows from.
  if (!gl_FrontFacing && u_sway <= 0.0) geometric = -geometric;
  vec3 n = u_has_normal_map ? apply_normal_map(geometric) : geometric;
  vec3 surface = texture(u_metallic_roughness_map, v_uv).rgb;
  float occlusion =
      mix(1.0, texture(u_occlusion_map, v_uv).r, u_occlusion_strength);

  if (u_alpha_cutoff > 0.0) {
    if (base.a < u_alpha_cutoff) discard;
    base.a = 1.0;
  }
  if (u_fade_distance > 0.0) {
    // Dissolve into a dither pattern, which needs no sorting.
    float remaining = (u_fade_distance - distance(v_world, u_camera_position)) /
                      (u_fade_distance * 0.3);
    if (remaining < hash(gl_FragCoord.xy)) discard;
  }

  if (u_sway > 0.0) {
    float keep = foliage_opacity();
    if (keep < 1.0 && keep <= pattern(gl_FragCoord.xy)) discard;
  }

  vec3 color;
  // Whatever emits light blooms, and so do the brightest reflections.
  vec3 glow = emissive;
  if (u_unlit) {
    color = to_srgb(clamp(base.rgb + emissive, 0.0, 1.0));
  } else {
    float roughness = clamp(u_roughness * surface.g, 0.05, 1.0);
    float metallic = clamp(u_metallic * surface.b, 0.0, 1.0);
    vec3 albedo = base.rgb * (1.0 + v_gust * 0.45); // gusts show as a shimmer
    vec3 diffuse = albedo * (1.0 - metallic);
    vec3 f0 = mix(vec3(0.04), albedo, metallic);
    // Foliage skips the specular sheen, which sparkles on thin blades.
    if (u_sway > 0.0) f0 = vec3(0.005);
    color = illuminate(n, geometric, diffuse, f0, roughness, occlusion);
    glow += bright_part(color);
    color = to_srgb(tone_map(color + emissive));
  }
  write_surface(color, base.a, glow);
}
