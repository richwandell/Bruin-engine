uniform vec4 u_particle[3];

#define u_camera_right u_particle[0].xyz
#define u_camera_up u_particle[1].xyz
#define u_glow u_particle[2].x
#define u_additive (u_particle[2].y > 0.5)
