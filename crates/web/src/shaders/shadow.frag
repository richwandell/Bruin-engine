in vec2 v_uv;
in float v_alpha;

uniform float u_alpha;
uniform float u_alpha_cutoff;
uniform sampler2D u_texture;

// Depth only, but cut-out materials must cast cut-out shadows.
void main() {
  if (u_alpha_cutoff > 0.0 &&
      u_alpha * v_alpha * texture(u_texture, v_uv).a < u_alpha_cutoff) {
    discard;
  }
}
