// Ground made of four tiling textures, weighted per vertex: grass in red, rock
// in green, sand in blue and dirt in alpha. Rock is projected from three sides
// so that cliffs are not smeared.
in vec3 v_normal;
in vec4 v_color;

uniform vec4 u_color;
uniform float u_layer_scale;
uniform sampler2D u_layer0;
uniform sampler2D u_layer1;
uniform sampler2D u_layer2;
uniform sampler2D u_layer3;

float brightness(vec3 c) { return dot(c, vec3(0.3, 0.55, 0.15)); }

void main() {
  vec3 n = normalize(v_normal);
  vec2 uv = v_world.xz * u_layer_scale;
  float broad = noise(v_world.xz * 0.055);
  float fine = noise(v_world.xz * 0.27);

  // Two scales and large patches of tint hide the tiling.
  vec3 grass = mix(texture(u_layer0, uv).rgb, texture(u_layer0, uv * 0.27 + 0.4).rgb, 0.45);
  grass *= mix(vec3(0.78, 0.9, 0.72), vec3(1.28, 1.14, 0.78), broad) * (0.9 + 0.2 * fine);

  vec3 side = pow(abs(n), vec3(4.0));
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

  vec3 color = illuminate(n, n, albedo, vec3(0.012), 0.95, 1.0);
  out_color = vec4(apply_fog(to_srgb(tone_map(color))), 1.0);
}
