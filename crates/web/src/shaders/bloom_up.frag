// Spreads a smaller level of the glow, to be added to the next larger one.
in vec2 v_uv;
uniform sampler2D u_source;
out vec4 out_color;

void main() {
  vec2 texel = 1.0 / vec2(textureSize(u_source, 0));
  vec3 sum = vec3(0.0);
  for (int x = -1; x <= 1; x++) {
    for (int y = -1; y <= 1; y++) {
      float weight = (2.0 - abs(float(x))) * (2.0 - abs(float(y)));
      sum += texture(u_source, v_uv + texel * vec2(x, y)).rgb * weight;
    }
  }
  out_color = vec4(sum / 16.0, 1.0);
}
