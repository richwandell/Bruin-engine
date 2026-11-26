/** A follow camera that stays out of the scenery. */
import { vec3, type Engine, type Vec3 } from "game-engine";
import { clamp, mix } from "./noise";
import type { Player } from "./player";
import { SEA, type Terrain } from "./terrain";

export class FollowCamera {
  /** Which side of the player the camera is on; 0 looks toward -Z. */
  yaw = 0;
  pitch = 0.33;
  distance = 8.5;
  private focus: Vec3;
  private reach = 8.5;
  /** Seconds since the viewer last turned the camera. */
  private untouched = 10;
  /** Below 1 while closing in on a seated squirrel. */
  private closeness = 1;

  constructor(
    private readonly engine: Engine,
    private readonly terrain: Terrain,
    private readonly player: Player,
  ) {
    this.focus = vec3.add(player.position, [0, 1, 0]);
    engine.camera.setPerspective({ fov: 0.95, near: 0.2, far: 900 });
  }

  /** Swings round behind the player. */
  recenter(): void {
    this.yaw = this.player.yaw + Math.PI;
    this.pitch = 0.33;
  }

  update(dt: number): void {
    const { input } = this.engine;
    const dragging = input.isMouseDown(0) || input.isMouseDown(2);
    const turn = input.axis("KeyQ", "KeyE");
    if (dragging) {
      this.yaw -= input.mouseDelta.x * 0.0065;
      this.pitch += input.mouseDelta.y * 0.005;
    }
    this.yaw += turn * 2.2 * dt;
    this.pitch = clamp(this.pitch, -0.12, 1.25);
    this.distance = clamp(this.distance * Math.exp(input.wheelDelta * 0.001), 3.5, 20);
    this.untouched = dragging || turn !== 0 ? 0 : this.untouched + dt;

    // Drift behind the player while it walks across or away from the view.
    const [vx, vy, vz] = this.player.body.velocity;
    const speed = Math.hypot(vx, vz);
    if (speed > 1 && this.untouched > 1.5) {
      const behind = Math.atan2(-vx, -vz) - this.yaw;
      const difference = Math.atan2(Math.sin(behind), Math.cos(behind));
      // Walking toward the camera should not whip it around.
      if (Math.abs(difference) < 2.3) {
        this.yaw += difference * Math.min(1, speed / 7) * 0.9 * dt;
      }
    }

    // When it settles down to eat, come round and have a closer look.
    const seated = this.player.state === "sit";
    if (seated && this.untouched > 3) {
      const front = this.player.yaw + 0.55 - this.yaw;
      this.yaw += Math.atan2(Math.sin(front), Math.cos(front)) * (1 - Math.exp(-0.7 * dt));
    }
    this.closeness = mix(this.closeness, seated ? 0.55 : 1, 1 - Math.exp(-(seated ? 0.9 : 4) * dt));
    const wanted = this.distance * this.closeness;

    // Follow quickly across the ground, and lazily through jumps.
    const target = vec3.add(this.player.position, [0, 1.05, 0]);
    const settled = this.player.body.grounded || vy < -9 || this.player.state === "swim";
    const flat = 1 - Math.exp(-12 * dt);
    const lift = 1 - Math.exp(-(settled ? 6 : 1.6) * dt);
    this.focus = [
      mix(this.focus[0], target[0], flat),
      mix(this.focus[1], target[1], lift),
      mix(this.focus[2], target[2], flat),
    ];
    // Never let the player leave the screen vertically.
    this.focus[1] = clamp(this.focus[1], target[1] - 2.6, target[1] + 2);

    const level = Math.cos(this.pitch);
    const away: Vec3 = [Math.sin(this.yaw) * level, Math.sin(this.pitch), Math.cos(this.yaw) * level];
    const hit = this.engine.raycastColliders(this.focus, away, { maxDistance: wanted + 0.4 });
    const room = hit ? Math.max(1.4, hit.distance - 0.4) : wanted;
    // Come in at once, back out gently.
    this.reach = room < this.reach ? room : mix(this.reach, room, 1 - Math.exp(-3 * dt));
    const position = vec3.add(this.focus, vec3.scale(away, this.reach));
    const floor = Math.max(this.terrain.heightAt(position[0], position[2]) + 0.45, SEA + 0.7);
    position[1] = Math.max(position[1], floor);

    this.engine.camera.position = position;
    this.engine.camera.lookAt(this.focus);
  }
}
