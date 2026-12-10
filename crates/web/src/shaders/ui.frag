// Draws each kind of interface quad. Colors are sRGB and written as they are:
// this goes on top of the finished picture.
uniform sampler2D u_image;
uniform sampler2D u_atlas;
// The image is sampled as linear light, and has to be turned back.
uniform bool u_encode;

in vec2 v_local;
in vec2 v_uv;
flat in vec2 v_half;
flat in vec4 v_color;
flat in vec4 v_second;
flat in vec4 v_params;

out vec4 color;

// Distance outside a box with rounded corners; negative inside.
float box(vec2 p, vec2 half_size, float radius) {
  vec2 q = abs(p) - half_size + radius;
  return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

// How much of a pixel is inside, from its distance to the edge.
float cover(float distance) {
  return clamp(0.5 - distance / max(fwidth(distance), 1e-4), 0.0, 1.0);
}

void main() {
  float radius = v_params.x;
  float extra = v_params.y;
  float kind = v_params.w;
  if (kind == 4.0) {
    color = vec4(v_color.rgb, v_color.a * texture(u_atlas, v_uv).r);
    return;
  }
  if (kind == 2.0) {
    // A shadow: the box without its margin, fading over twice the blur.
    float outside = box(v_local, max(v_half - extra, 0.0), radius);
    float shade = extra > 0.0 ? 1.0 - smoothstep(-extra, extra, outside) : cover(outside);
    color = vec4(v_color.rgb, v_color.a * shade);
    return;
  }
  float edge = box(v_local, v_half, radius);
  if (kind == 1.0) {
    // A border: the box less the box inside it.
    color = vec4(v_color.rgb, v_color.a * cover(edge) * (1.0 - cover(edge + extra)));
    return;
  }
  if (kind == 3.0) {
    vec4 picture = texture(u_image, v_uv);
    if (u_encode) {
      picture.rgb = mix(picture.rgb * 12.92,
                        1.055 * pow(picture.rgb, vec3(1.0 / 2.4)) - 0.055,
                        step(0.0031308, picture.rgb));
    }
    color = picture * v_color;
    color.a *= cover(edge);
    return;
  }
  // A fill, blending from one color to the other across the box.
  vec2 way = vec2(sin(extra), cos(extra));
  float length_across = 2.0 * dot(abs(way), v_half);
  float share = clamp(dot(v_local, way) / max(length_across, 1e-4) + 0.5, 0.0, 1.0);
  color = mix(v_color, v_second, share);
  color.a *= cover(edge);
}
