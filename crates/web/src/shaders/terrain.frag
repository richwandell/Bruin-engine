// Ground made of four tiling textures, weighted per vertex: grass in red, rock
// in green, sand in blue and dirt in alpha. Rock is projected from three sides
// so that cliffs are not smeared. Each layer may have a normal and roughness
// map, projected the same way.
in vec3 v_normal;
in vec4 v_color;

uniform vec4 u_color;
uniform float u_layer_scale;
uniform sampler2D u_layer0;
uniform sampler2D u_layer1;
uniform sampler2D u_layer2;
uniform sampler2D u_layer3;

uniform bool u_has_surfaces;
uniform sampler2D u_surface0;
uniform sampler2D u_surface1;
uniform sampler2D u_surface2;
uniform sampler2D u_surface3;
uniform float u_normal_scale;
uniform vec2 u_wet; // water level and how far above it stays wet; 0 is dry

float brightness(vec3 c) { return dot(c, vec3(0.3, 0.55, 0.15)); }

// How steeply a normal map's sample leans toward the texture's right and top.
vec2 lean(vec4 map) {
  vec3 n = map.xyz * 2.0 - 1.0;
  return n.xy / max(n.z, 0.25);
}

void main() {
  vec3 geometric = normalize(v_normal);
  vec2 uv = v_world.xz * u_layer_scale;
  float broad = noise(v_world.xz * 0.055);
  float fine = noise(v_world.xz * 0.27);

  // Two scales and large patches of tint hide the tiling.
  vec3 grass = mix(texture(u_layer0, uv).rgb, texture(u_layer0, uv * 0.27 + 0.4).rgb, 0.45);
  grass *= mix(vec3(0.78, 0.9, 0.72), vec3(1.28, 1.14, 0.78), broad) * (0.9 + 0.2 * fine);

  vec3 side = pow(abs(geometric), vec3(4.0));
  side /= side.x + side.y + side.z;
  float s = u_layer_scale * 0.8;
  vec3 rock = texture(u_layer1, v_world.zy * s).rgb * side.x +
              texture(u_layer1, v_world.xz * s).rgb * side.y +
              texture(u_layer1, v_world.xy * s).rgb * side.z;
  rock *= 0.85 + 0.3 * broad;

  vec3 sand = texture(u_layer2, uv).rgb * (0.92 + 0.16 * fine);
  vec3 dirt = texture(u_layer3, uv).rgb * (0.88 + 0.24 * broad);

  // Brighter texels win near boundaries, for ragged edges instead of fades.
  vec4 height = v_color + 0.4 * vec4(brightness(grass), brightness(rock),
                                     brightness(sand), brightness(dirt));
  height *= step(vec4(0.01), v_color);
  float floor_height = max(max(height.r, height.g), max(height.b, height.a)) - 0.18;
  vec4 blend = max(height - floor_height, 0.0);
  blend /= max(blend.r + blend.g + blend.b + blend.a, 1e-4);

  vec3 albedo = grass * blend.r + rock * blend.g + sand * blend.b + dirt * blend.a;
  albedo *= u_color.rgb;

  vec3 n = geometric;
  float roughness = 0.95;
  float f0 = 0.012;
  if (u_has_surfaces) {
    vec4 flat0 = texture(u_surface0, uv);
    vec4 flat2 = texture(u_surface2, uv);
    vec4 flat3 = texture(u_surface3, uv);
    vec4 rock_x = texture(u_surface1, v_world.zy * s);
    vec4 rock_y = texture(u_surface1, v_world.xz * s);
    vec4 rock_z = texture(u_surface1, v_world.xy * s);

    // Seen from above a texture's right is +X and its top -Z. On the sides the
    // textures run upward, so their tops point down.
    vec2 level = lean(flat0) * blend.r + lean(flat2) * blend.b + lean(flat3) * blend.a;
    vec2 x = lean(rock_x);
    vec2 y = lean(rock_y);
    vec2 z = lean(rock_z);
    vec3 crag = vec3(0.0, -x.y, x.x) * side.x + vec3(y.x, 0.0, -y.y) * side.y +
                vec3(z.x, -z.y, 0.0) * side.z;
    n = normalize(geometric +
                  (vec3(level.x, 0.0, -level.y) + crag * blend.g) * u_normal_scale);

    float rough_rock = dot(vec3(rock_x.a, rock_y.a, rock_z.a), side);
    roughness = clamp(dot(blend, vec4(flat0.a, rough_rock, flat2.a, flat3.a)), 0.05, 1.0);
    f0 = 0.025;
  }

  if (u_wet.y > 0.0) {
    // A ragged band that fades above the water, and below it where the water
    // itself takes over.
    float above = v_world.y - u_wet.x + (fine - 0.5) * u_wet.y * 0.6;
    float wet = (1.0 - smoothstep(u_wet.y * 0.3, u_wet.y, above)) *
                smoothstep(-u_wet.y * 2.0, -u_wet.y * 0.5, above);
    albedo *= 1.0 - 0.5 * wet;
    roughness = mix(roughness, 0.25, wet);
    f0 = mix(f0, 0.03, wet);
    // Water fills the hollows.
    n = normalize(mix(n, geometric, 0.6 * wet));
  }

  vec3 color = illuminate(n, geometric, albedo, vec3(f0), roughness, 1.0);
  write_surface(to_srgb(tone_map(color)), 1.0, bright_part(color));
}
