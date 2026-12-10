// The interface: one quad an item, placed in logical pixels from the top left.
// The five attributes are laid out by `Ui` in bruin-core.
layout(location = 0) in vec4 a_rect;
layout(location = 1) in vec4 a_uv;
layout(location = 2) in vec4 a_color;
layout(location = 3) in vec4 a_second;
layout(location = 4) in vec4 a_params; // radius, extra, unused, kind

uniform vec2 u_size;

out vec2 v_local;
out vec2 v_uv;
flat out vec2 v_half;
flat out vec4 v_color;
flat out vec4 v_second;
flat out vec4 v_params;

void main() {
  vec2 corner = vec2(gl_VertexID & 1, gl_VertexID >> 1);
  // Boxes and images reach a pixel past their edge, to smooth it. A shadow has
  // its own margin, and a glyph its own smoothing.
  float kind = a_params.w;
  float grow = kind == 2.0 || kind == 4.0 ? 0.0 : 1.0;
  vec2 position = a_rect.xy - grow + corner * (a_rect.zw + 2.0 * grow);
  v_local = position - (a_rect.xy + a_rect.zw * 0.5);
  v_half = a_rect.zw * 0.5;
  v_uv = mix(a_uv.xy, a_uv.zw, (position - a_rect.xy) / max(a_rect.zw, vec2(1e-4)));
  v_color = a_color;
  v_second = a_second;
  v_params = a_params;
  // An image may be turned about its middle, clockwise as seen.
  if (kind == 3.0 && a_params.y != 0.0) {
    vec2 turn = vec2(cos(a_params.y), sin(a_params.y));
    position += mat2(turn.x - 1.0, turn.y, -turn.y, turn.x - 1.0) * v_local;
  }
  gl_Position = vec4(position / u_size * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
}
