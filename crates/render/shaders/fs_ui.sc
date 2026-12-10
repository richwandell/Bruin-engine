$input v_local, v_uv, v_half, v_color, v_second, v_params

#include <bgfx_shader.sh>
#include "ui.sh"

// Draws each kind of interface quad. Colors are sRGB and written as they are:
// this goes on top of the finished picture.
SAMPLER2D(s_image, 0);
SAMPLER2D(s_atlas, 1);

// Distance outside a box with rounded corners; negative inside.
float rounded_box(vec2 p, vec2 half_size, float radius) {
  vec2 q = abs(p) - half_size + radius;
  return length(max(q, vec2_splat(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

// How much of a pixel is inside, from its distance to the edge.
float cover(float distance) {
  return clamp(0.5 - distance / max(fwidth(distance), 1e-4), 0.0, 1.0);
}

void main() {
  vec4 color;
  float radius = v_params.x;
  float extra = v_params.y;
  float kind = v_params.w;
  if (kind == 4.0) {
    color = vec4(v_color.rgb, v_color.a * texture2D(s_atlas, v_uv).r);
    gl_FragColor = color;
    return;
  }
  if (kind == 2.0) {
    // A shadow: the box without its margin, fading over twice the blur.
    float outside = rounded_box(v_local, max(v_half - extra, vec2_splat(0.0)), radius);
    float shade = extra > 0.0 ? 1.0 - smoothstep(-extra, extra, outside) : cover(outside);
    color = vec4(v_color.rgb, v_color.a * shade);
    gl_FragColor = color;
    return;
  }
  float edge = rounded_box(v_local, v_half, radius);
  if (kind == 1.0) {
    // A border: the box less the box inside it.
    color = vec4(v_color.rgb, v_color.a * cover(edge) * (1.0 - cover(edge + extra)));
    gl_FragColor = color;
    return;
  }
  if (kind == 3.0) {
    vec4 picture = texture2D(s_image, v_uv);
    if (u_ui.z > 0.5) {
      picture.rgb = mix(picture.rgb * 12.92,
                        1.055 * pow(picture.rgb, vec3_splat(1.0 / 2.4)) - 0.055,
                        step(vec3_splat(0.0031308), picture.rgb));
    }
    color = picture * v_color;
    color.a *= cover(edge);
    gl_FragColor = color;
    return;
  }
  // A fill, blending from one color to the other across the box.
  vec2 way = vec2(sin(extra), cos(extra));
  float length_across = 2.0 * dot(abs(way), v_half);
  float share = clamp(dot(v_local, way) / max(length_across, 1e-4) + 0.5, 0.0, 1.0);
  color = mix(v_color, v_second, share);
  color.a *= cover(edge);
  gl_FragColor = color;
}
