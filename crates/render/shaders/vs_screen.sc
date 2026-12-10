$input a_position
$output v_uv

#include <bgfx_shader.sh>

// One triangle covering the screen.
void main()
{
	v_uv = a_position.xy * 0.5 + 0.5;
#if !BGFX_SHADER_LANGUAGE_GLSL
	// A render target's first row is its top here.
	v_uv.y = 1.0 - v_uv.y;
#endif
	gl_Position = vec4(a_position.xy, 0.0, 1.0);
}
