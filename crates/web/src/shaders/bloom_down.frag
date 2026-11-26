// Halves the glow, averaging a neighborhood so that small lights do not flicker.
in vec2 v_uv;
uniform sampler2D u_source;
out vec4 out_color;

void main() {
  vec2 texel = 1.0 / vec2(textureSize(u_source, 0));
  vec3 sum = texture(u_source, v_uv).rgb * 4.0;
  sum += texture(u_source, v_uv + texel * vec2(-1.0, -1.0)).rgb;
  sum += texture(u_source, v_uv + texel * vec2(1.0, -1.0)).rgb;
  sum += texture(u_source, v_uv + texel * vec2(-1.0, 1.0)).rgb;
  sum += texture(u_source, v_uv + texel * vec2(1.0, 1.0)).rgb;
  // A limit, so that one extreme pixel cannot flood the screen.
  out_color = vec4(min(sum / 8.0, vec3(64.0)), 1.0);
}
