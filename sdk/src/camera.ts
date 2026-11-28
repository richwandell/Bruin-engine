import type { Engine as Core } from "../wasm/bruin_wasm.js";
import type { Vec3 } from "./math.js";

export interface ScreenPoint {
  /** CSS pixels from the canvas's top left. May lie outside it. */
  x: number;
  y: number;
  /** Distance in front of the camera. */
  depth: number;
}

export interface Ray {
  origin: Vec3;
  direction: Vec3;
}

/** The viewpoint. It looks down its local -Z axis. */
export class Camera {
  /** @internal */
  constructor(
    private readonly core: Core,
    private readonly canvas: HTMLCanvasElement,
  ) {}

  get position(): Vec3 {
    const p = this.core.camera_position();
    return [p[0]!, p[1]!, p[2]!];
  }
  set position([x, y, z]: Readonly<Vec3>) {
    this.core.set_camera_position(x, y, z);
  }

  /** Unit vector the camera is looking along. */
  get forward(): Vec3 {
    const f = this.core.camera_forward();
    return [f[0]!, f[1]!, f[2]!];
  }

  lookAt([x, y, z]: Readonly<Vec3>): this {
    this.core.camera_look_at(x, y, z);
    return this;
  }

  /** Radians, applied as yaw (Y), then pitch (X), then roll (Z). */
  setEuler(x: number, y: number, z: number): this {
    this.core.set_camera_euler(x, y, z);
    return this;
  }

  /** `fov` is the vertical field of view in radians. */
  setPerspective({ fov = Math.PI / 3, near = 0.1, far = 1000 } = {}): this {
    this.core.set_perspective(fov, near, far);
    return this;
  }

  /** `height` is the vertical extent of the view in world units. */
  setOrthographic({ height = 10, near = 0.1, far = 1000 } = {}): this {
    this.core.set_orthographic(height, near, far);
    return this;
  }

  /**
   * Where a world point appears, for placing HTML over it. `null` if it is
   * behind the camera.
   */
  worldToScreen([x, y, z]: Readonly<Vec3>): ScreenPoint | null {
    const p = this.core.camera_project(x, y, z);
    if (p.length === 0) return null;
    return {
      x: ((p[0]! + 1) / 2) * (this.canvas.clientWidth || 1),
      y: ((1 - p[1]!) / 2) * (this.canvas.clientHeight || 1),
      depth: p[2]!,
    };
  }

  /** World space ray under a point given in CSS pixels from the canvas's top left. */
  screenRay(x: number, y: number): Ray {
    const ndcX = (x / (this.canvas.clientWidth || 1)) * 2 - 1;
    const ndcY = 1 - (y / (this.canvas.clientHeight || 1)) * 2;
    const r = this.core.camera_ray(ndcX, ndcY);
    return { origin: [r[0]!, r[1]!, r[2]!], direction: [r[3]!, r[4]!, r[5]!] };
  }
}
