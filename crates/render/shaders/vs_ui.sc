$input a_position, i_data0, i_data1, i_data2, i_data3, i_data4
$output v_local, v_uv, v_half, v_color, v_second, v_params

#include <bgfx_shader.sh>
#include "ui.sh"

// The interface: one quad an item, placed in logical pixels from the top left.
// The five instance values are laid out by `Ui` in bruin-core: rectangle, UVs,
// two colors, then radius, extra, unused and kind.
void main()
{
	vec4 rect = i_data0;
	vec4 params = i_data4;
	// The corners of the shared quad run from -1 to 1.
	vec2 corner = a_position.xy * 0.5 + 0.5;
	// Boxes and images reach a pixel past their edge, to smooth it. A shadow
	// has its own margin, and a glyph its own smoothing.
	float kind = params.w;
	float grow = kind == 2.0 || kind == 4.0 ? 0.0 : 1.0;
	vec2 position = rect.xy - grow + corner * (rect.zw + 2.0 * grow);
	v_local = position - (rect.xy + rect.zw * 0.5);
	v_half = rect.zw * 0.5;
	v_uv = mix(i_data1.xy, i_data1.zw, (position - rect.xy) / max(rect.zw, vec2_splat(1e-4)));
	v_color = i_data2;
	v_second = i_data3;
	v_params = params;
	// An image may be turned about its middle, clockwise as seen.
	if (kind == 3.0 && params.y != 0.0)
	{
		float c = cos(params.y);
		float s = sin(params.y);
		position += vec2((c - 1.0) * v_local.x - s * v_local.y,
			s * v_local.x + (c - 1.0) * v_local.y);
	}
	gl_Position = vec4(position / u_ui.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
}
