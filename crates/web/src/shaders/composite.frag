// Adds the bloom to the finished scene and grades the result. With no bloom and
// neutral grading the scene passes through unchanged.
in vec2 v_uv;
uniform sampler2D u_source; // the scene, sRGB
uniform sampler2D u_bloom;  // linear
uniform float u_strength;
uniform float u_saturation;
uniform float u_contrast;
uniform float u_vignette;
out vec4 out_color;

vec3 to_linear(vec3 c) {
  return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(0.04045, c));
}

vec3 to_srgb(vec3 c) {
  return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(0.0031308, c));
}

// Noise of one step of the output, which hides banding in soft glows.
float dither(vec2 pixel) {
  return (fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
}

void main() {
  vec3 color = texture(u_source, v_uv).rgb;
  vec3 glow = texture(u_bloom, v_uv).rgb * u_strength;
  if (max(glow.r, max(glow.g, glow.b)) > 0.0005) {
    // Added like light on film: it brightens toward white without clipping.
    vec3 light = to_linear(color);
    light += (1.0 - exp(-glow)) * (1.0 - light);
    color = to_srgb(light) + dither(gl_FragCoord.xy);
  }
  float luma = dot(color, vec3(0.2126, 0.7152, 0.0722));
  color = mix(vec3(luma), color, u_saturation);
  color = (color - 0.5) * u_contrast + 0.5;
  vec2 from_middle = v_uv - 0.5;
  color *= 1.0 - u_vignette * smoothstep(0.1, 0.5, dot(from_middle, from_middle));
  out_color = vec4(color, 1.0);
}
