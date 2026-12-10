vec3 v_world     : TEXCOORD0 = vec3(0.0, 0.0, 0.0);
vec3 v_normal    : NORMAL    = vec3(0.0, 1.0, 0.0);
vec2 v_uv        : TEXCOORD1 = vec2(0.0, 0.0);
vec4 v_color     : COLOR0    = vec4(1.0, 1.0, 1.0, 1.0);
float v_gust     : TEXCOORD2 = 0.0;
float v_alpha    : TEXCOORD3 = 1.0;
float v_depth    : TEXCOORD2 = 0.0;
float v_crest    : TEXCOORD3 = 0.0;
vec3 v_direction : TEXCOORD0 = vec3(0.0, 0.0, 1.0);
vec2 v_corner    : TEXCOORD1 = vec2(0.0, 0.0);
vec4 v_particle  : COLOR0    = vec4(1.0, 1.0, 1.0, 1.0);
vec2 v_local     : TEXCOORD0 = vec2(0.0, 0.0);
vec2 v_half      : TEXCOORD2 = vec2(0.0, 0.0);
vec4 v_second    : COLOR1    = vec4(1.0, 1.0, 1.0, 1.0);
vec4 v_params    : TEXCOORD3 = vec4(0.0, 0.0, 0.0, 0.0);

vec3 a_position  : POSITION;
vec3 a_normal    : NORMAL;
vec2 a_texcoord0 : TEXCOORD0;
vec4 a_color0    : COLOR0;
vec4 a_indices   : BLENDINDICES;
vec4 a_weight    : BLENDWEIGHT;

vec4 i_data0     : TEXCOORD7;
vec4 i_data1     : TEXCOORD6;
vec4 i_data2     : TEXCOORD5;
vec4 i_data3     : TEXCOORD4;
vec4 i_data4     : TEXCOORD3;
