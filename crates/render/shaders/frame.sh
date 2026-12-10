// What every program of the scene needs to know about the frame. `Frame` in
// `src/uniforms.rs` fills these in the same order.
uniform vec4 u_frame[13];

#define u_camera_position u_frame[0].xyz
#define u_orthographic (u_frame[0].w > 0.5)
#define u_camera_forward u_frame[1].xyz
#define u_point_count int(u_frame[1].w + 0.5)
#define u_sun_direction u_frame[2].xyz
#define u_shadows (u_frame[2].w > 0.5)
#define u_sun_color u_frame[3].xyz
#define u_ray_shadows (u_frame[3].w > 0.5)
#define u_sun_disc u_frame[4].xyz
#define u_trace_end int(u_frame[4].w + 0.5)
#define u_ambient_sky u_frame[5].xyz
#define u_shadow_normal_bias u_frame[5].w
#define u_ambient_ground u_frame[6].xyz
#define u_bloom_threshold u_frame[6].w
#define u_wind u_frame[7]
#define u_interactor u_frame[8]
#define u_fog_color u_frame[9].xyz
#define u_fog (u_frame[9].w > 0.5)
#define u_fog_range u_frame[10].xy
#define u_clouds u_frame[10].z
// Set where a texture's first row is its top, as on Metal.
#define u_flip_v (u_frame[10].w > 0.5)
#define u_sky_top u_frame[11].xyz
#define u_sky_horizon u_frame[12].xyz
