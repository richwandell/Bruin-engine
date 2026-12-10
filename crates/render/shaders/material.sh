// The material of what is being drawn. `material` in `src/uniforms.rs` fills
// these in the same order.
uniform vec4 u_material[13];

#define u_color u_material[0]
#define u_emissive u_material[1].xyz
#define u_metallic u_material[1].w
#define u_roughness u_material[2].x
#define u_unlit (u_material[2].y > 0.5)
#define u_alpha_cutoff u_material[2].z
#define u_sway u_material[2].w
#define u_fade_distance u_material[3].x
#define u_has_normal_map (u_material[3].y > 0.5)
#define u_normal_scale u_material[3].z
#define u_occlusion_strength u_material[3].w
#define u_uv_scale u_material[4].xy
#define u_layer_scale u_material[4].z
#define u_has_surfaces (u_material[4].w > 0.5)
#define u_wet u_material[5].xy
#define u_foam u_material[5].z
#define u_shallow u_material[6].xyz
#define u_deep u_material[7].xyz
#define MATERIAL_WAVES 8
#define u_wave_phase u_material[12]
