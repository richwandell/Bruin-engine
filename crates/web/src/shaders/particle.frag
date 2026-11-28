in vec2 v_corner;
in vec4 v_particle;

uniform float u_glow;
uniform bool u_additive;

void main() {
  float alpha = v_particle.a * (1.0 - smoothstep(0.35, 1.0, length(v_corner)));
  if (alpha < 0.004) discard;
  vec3 color = to_srgb(tone_map(v_particle.rgb));
  vec3 glow = v_particle.rgb * u_glow;
  if (u_additive) {
    // Light fades into fog rather than taking its color.
    float clear = 1.0 - fog_amount();
    out_color = vec4(color * clear, alpha);
    out_glow = vec4(glow * clear, alpha);
  } else {
    write_surface(color, alpha, glow);
  }
}
