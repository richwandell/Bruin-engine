// `u_post[0]` is the size of one texel of the source, then the bloom's strength
// and the saturation. `u_post[1]` is the contrast and the vignette.
uniform vec4 u_post[2];

SAMPLER2D(s_source, 0);
