/**
 * The squirrel: platform game movement (walk, run, jumps that chain, swimming)
 * and which animation goes with it. It sits down for a snack when left alone.
 */
import {
  vec3,
  type Engine,
  type Entity,
  type Material,
  type Model,
  type Vec3,
} from "game-engine";
import { clamp, mix, smooth } from "./noise";
import { SEA, type Terrain } from "./terrain";

const WALK = 3.2;
const RUN = 7.2;
const SWIM = 3.2;
/** Take-off speeds of the first, second and third jump of a chain. */
const JUMPS = [9.4, 11.2, 13.6];
const BOUNCE = 17;
/** How long it stands still before sitting down. */
const SIT_AFTER = 4;
/** How deep the feet are below the surface while swimming. */
const FLOAT = 0.42;

export type State = "idle" | "walk" | "run" | "sit" | "jump" | "fall" | "swim";

export interface Intent {
  /** Wanted direction over the ground, length 0 or 1. */
  move: [number, number];
  run: boolean;
  jumpPressed: boolean;
  jumpHeld: boolean;
}

export class Player {
  state: State = "idle";
  yaw = Math.PI;
  /** Seconds before sitting; tests shorten it. */
  sitAfter = SIT_AFTER;
  readonly entity: Entity;
  readonly body;
  readonly instance: Entity;
  private readonly acorn: Entity;
  private readonly shadow: Entity;
  /** A soft light that keeps the squirrel readable in the shade. */
  private readonly glow: Entity;
  private idleFor = 0;
  private seatedFor = 0;
  private airFor = 0;
  private groundedFor = 0;
  private jumpWanted = 0;
  private chain = 0;
  private flip = 0;
  private cutAllowed = false;

  constructor(
    private readonly engine: Engine,
    private readonly terrain: Terrain,
    private readonly water: Material,
    model: Model,
    acorn: Model,
    private readonly start: Vec3,
  ) {
    this.entity = engine.spawn({ name: "player", position: start });
    this.instance = model.instantiate({ parent: this.entity });
    this.body = engine.createCharacter(this.entity, {
      radius: 0.32,
      height: 1,
      maxSlope: (49 * Math.PI) / 180,
      snapDistance: 0.4,
    });
    this.acorn = acorn.instantiate({ scale: 0.5, visible: false });
    // A soft spot under the feet shows where a jump will land.
    this.shadow = engine.spawn({
      mesh: engine.createCylinder({ radiusTop: 0.34, radiusBottom: 0.34, height: 0.01 }),
      material: engine.createMaterial({ color: "#000000", opacity: 0.28, unlit: true }),
      castShadow: false,
    });
    this.glow = engine.spawn({ light: { color: "#ffe6c4", intensity: 1.3, range: 3.4 } });
    this.animator.play("Idle");
    this.animator.onFinished((clip) => {
      if (clip === "SitDown" && this.state === "sit") this.animator.play("Sit", { fade: 0.15 });
    });
  }

  private get animator() {
    return this.instance.animator!;
  }

  get position(): Vec3 {
    return this.entity.position;
  }

  respawn(): void {
    this.entity.position = this.start;
    this.body.velocity = [0, 0, 0];
  }

  /** Height of the water surface here, including waves. */
  private surface(x: number, z: number): number {
    const depth = SEA - this.terrain.heightAt(x, z);
    const calm = clamp(depth / 1.5, 0.08, 1);
    return SEA + this.engine.waterHeight(this.water, x, z) * calm;
  }

  /** Call once a frame, before the engine steps. */
  update(dt: number, intent: Intent, bouncy: Set<Entity>): void {
    const { body, entity } = this;
    let [x, y, z] = entity.position;
    let [vx, vy, vz] = body.velocity;
    const grounded = body.grounded;
    const moving = intent.move[0] !== 0 || intent.move[1] !== 0;

    const surface = this.surface(x, z);
    const deep = surface - this.terrain.heightAt(x, z) > FLOAT + 0.2;
    const swimming =
      deep && y < surface - (this.state === "swim" ? FLOAT - 0.28 : FLOAT) && vy <= 2;

    this.airFor = grounded ? 0 : this.airFor + dt;
    this.groundedFor = grounded ? this.groundedFor + dt : 0;
    this.jumpWanted = intent.jumpPressed ? 0.14 : this.jumpWanted - dt;

    // Ease toward the wanted velocity: crisp on the ground, floaty in the air.
    const speed = swimming ? SWIM : intent.run ? RUN : WALK;
    const grip = swimming ? 4 : grounded ? 13 : moving ? 3.5 : 0.8;
    const ease = 1 - Math.exp(-grip * dt);
    vx = mix(vx, intent.move[0] * speed, ease);
    vz = mix(vz, intent.move[1] * speed, ease);

    let jumped = false;
    if (swimming) {
      body.gravityScale = 0;
      this.chain = 0;
      // A damped spring holds the squirrel at the surface.
      const lift = (surface - FLOAT - y) * 7;
      vy = mix(vy, clamp(lift, -3, 3.5), 1 - Math.exp(-6 * dt));
      if (this.jumpWanted > 0 && y > surface - FLOAT - 0.3) {
        vy = JUMPS[0]!;
        jumped = true;
      }
    } else {
      body.gravityScale = 1;
      const ground = body.ground;
      if (ground && bouncy.has(ground)) {
        vy = intent.jumpHeld ? BOUNCE * 1.12 : BOUNCE;
        jumped = true;
        this.chain = 2;
        this.cutAllowed = false;
      } else if (this.jumpWanted > 0 && this.airFor < 0.12) {
        // Jumping again right after landing, on the move, goes higher.
        const chained = this.chain > 0 && this.groundedFor < 0.22 && Math.hypot(vx, vz) > 1.5;
        this.chain = chained ? (this.chain % JUMPS.length) + 1 : 1;
        vy = JUMPS[this.chain - 1]!;
        jumped = true;
        this.cutAllowed = true;
        if (this.chain === 3) this.flip = 1;
      }
    }
    if (jumped) {
      this.jumpWanted = 0;
      this.airFor = 1;
    }
    // Letting go early makes a shorter hop.
    if (this.cutAllowed && !intent.jumpHeld && vy > 3) {
      vy *= 0.55;
      this.cutAllowed = false;
    }
    body.velocity = [vx, vy, vz];

    // Turn toward the way it is heading.
    if (moving) {
      const turn = Math.atan2(intent.move[0], intent.move[1]) - this.yaw;
      this.yaw += Math.atan2(Math.sin(turn), Math.cos(turn)) * (1 - Math.exp(-14 * dt));
    }
    entity.setEuler(0, this.yaw, 0);

    // The third jump is a somersault about its middle.
    this.flip = grounded && !jumped ? 0 : Math.max(0, this.flip - dt * 1.35);
    const angle = this.flip > 0 ? smooth(0, 1, 1 - this.flip) * Math.PI * 2 : 0;
    const pivot = 0.5;
    this.instance.setEuler(angle, 0, 0);
    this.instance.position = [0, pivot - Math.cos(angle) * pivot, -Math.sin(angle) * pivot];

    this.animate(dt, swimming, grounded && !jumped, moving, jumped, Math.hypot(vx, vz), vy);

    // Keep within the sea around the island.
    const out = Math.hypot(x, z);
    if (out > 84) entity.position = [(x / out) * 84, y, (z / out) * 84];
    if (y < -25) this.respawn();
    [x, y, z] = entity.position;
    this.engine.environment.setInteractor([x, y + 0.2, z], 1.05);
    this.placeShadow(swimming);
    this.placeAcorn();
    // Between the squirrel and the viewer, a little above.
    const chest: Vec3 = [x, y + 0.6, z];
    const toward = vec3.normalize(vec3.sub(this.engine.camera.position, chest));
    this.glow.position = vec3.add(chest, [toward[0] * 1.2, toward[1] * 1.2 + 0.5, toward[2] * 1.2]);
  }

  private animate(
    dt: number,
    swimming: boolean,
    grounded: boolean,
    moving: boolean,
    jumped: boolean,
    speed: number,
    rising: number,
  ): void {
    const animator = this.animator;
    const play = (state: State, clip: string, options = {}) => {
      this.state = state;
      animator.play(clip, options);
    };
    if (swimming && !jumped) {
      this.idleFor = 0;
      play("swim", "Swim", { speed: moving ? 1.4 : 0.8, fade: 0.2 });
    } else if (jumped) {
      this.idleFor = 0;
      play("jump", "Jump", { loop: false, restart: true, fade: 0.08 });
    } else if (!grounded && this.airFor > 0.14) {
      this.idleFor = 0;
      if (this.state !== "jump" || rising < 0.5) play("fall", "Fall", { fade: 0.22 });
    } else if (grounded && (moving || speed > 0.7)) {
      this.idleFor = 0;
      // From sitting, the slower fade reads as standing up.
      const fade = this.state === "sit" ? 0.32 : 0.16;
      if (speed > (WALK + RUN) / 2) {
        play("run", "Run", { speed: clamp(speed / RUN, 0.7, 1.15), fade });
      } else {
        play("walk", "Walk", { speed: clamp(speed / WALK, 0.55, 1.35), fade });
      }
    } else if (grounded) {
      this.idleFor += dt;
      if (this.state === "sit") {
        this.seatedFor += dt;
      } else if (this.idleFor > this.sitAfter) {
        this.seatedFor = 0;
        play("sit", "SitDown", { loop: false, fade: 0.2 });
      } else {
        play("idle", "Idle", { fade: 0.2 });
      }
    }
  }

  /** The snack appears in its paws once it has settled. */
  private placeAcorn(): void {
    const show = this.state === "sit" && this.seatedFor > 0.5;
    this.acorn.visible = show;
    if (!show) return;
    const left = this.instance.find("LeftHand")!.worldPosition;
    const right = this.instance.find("RightHand")!.worldPosition;
    const between = vec3.lerp(left, right, 0.5);
    const ahead: Vec3 = [Math.sin(this.yaw), 0, Math.cos(this.yaw)];
    this.acorn.position = vec3.add(between, [ahead[0] * 0.065, 0.012, ahead[2] * 0.065]);
    this.acorn.setEuler(0.25, this.yaw, 0);
  }

  private placeShadow(swimming: boolean): void {
    const [x, y, z] = this.entity.position;
    const hit = this.engine.raycastColliders([x, y + 0.5, z], [0, -1, 0], { maxDistance: 40 });
    this.shadow.visible = !swimming && hit !== null;
    if (!hit) return;
    const [nx, ny, nz] = hit.normal;
    this.shadow.position = vec3.add(hit.point, vec3.scale(hit.normal, 0.035));
    // Tilt from straight up to the surface normal.
    this.shadow.rotation = [0, 0, 0, 1];
    const tilt = Math.acos(clamp(ny, -1, 1));
    if (tilt > 0.01) this.shadow.rotate(vec3.normalize([nz, 0, -nx]), tilt);
    this.shadow.scale = clamp(1 - (y - hit.point[1]) / 16, 0.45, 1);
  }
}
