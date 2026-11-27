/**
 * Character animation: clips driven by movement, cross-fading, one-shot
 * actions, and inverse kinematics layered on top.
 */
import { Engine, vec3, type AimIK, type Entity, type LimbIK, type Model, type Vec3 } from "bruin-engine";

const HEIGHT = 1.9;
const WALK_SPEED = 1.5;
const RUN_SPEED = 4;

const element = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const clipList = element("clips");
const statusText = element("status");
const messageText = element("message");

const engine = await Engine.create(element<HTMLCanvasElement>("view"));
engine.environment
  .setBackground("#27324a")
  .setFog({ near: 18, far: 45 })
  .setSun({ direction: [-0.4, -1, -0.5], color: "#fff1d6", intensity: 1.2, shadowExtent: 10 })
  .setAmbient({ sky: "#9db4e8", ground: "#4a3d33", intensity: 0.6 });

const checker = new Uint8Array([
  ...[160, 166, 180, 255], ...[124, 131, 148, 255],
  ...[124, 131, 148, 255], ...[160, 166, 180, 255],
]);
engine.spawn({
  mesh: engine.createPlane({ width: 60, depth: 60 }),
  material: engine.createMaterial({
    texture: engine.createTexture({ width: 2, height: 2, data: checker }, { filter: "nearest" }),
    textureRepeat: [30, 30],
    roughness: 0.9,
  }),
});

const orb = engine.spawn({
  mesh: engine.createSphere({ radius: 0.07 }),
  material: engine.createMaterial({ color: "#ffd24a", unlit: true }),
  position: [-1.5, 1.5, 0.9],
  light: { color: "#ffc860", intensity: 1.5, range: 3 },
  castShadow: false,
});

// ----- characters ----------------------------------------------------------

/** Which clip to use for each kind of movement, matched by name. */
interface Moves {
  idle?: string;
  walk?: string;
  run?: string;
  action?: string;
}

interface Hero {
  model: Model;
  /** Moves and turns the character; the model instance is its child. */
  anchor: Entity;
  instance: Entity;
  moves: Moves;
  head: Entity | undefined;
  hand: Entity | undefined;
  look: AimIK | undefined;
  reach: LimbIK | undefined;
  yaw: number;
  /** Set for models built facing -Z rather than glTF's +Z. */
  turned: boolean;
  /** A clip chosen with a button, kept until the character moves. */
  chosen: string | null;
  acting: boolean;
}

/** The first descendant whose name matches. */
function findBone(root: Entity, pattern: RegExp): Entity | undefined {
  const queue = [root];
  for (const entity of queue) {
    // Some exporters number their nodes, as in "Head_06".
    if (pattern.test(entity.name.replace(/_\d+$/, ""))) return entity;
    queue.push(...entity.children);
  }
  return undefined;
}

function createHero(model: Model): Hero {
  const { size, center, min } = model.bounds;
  const scale = HEIGHT / (Math.max(size[1], size[0] / 2, size[2] / 2) || 1);
  const anchor = engine.spawn();
  const instance = model.instantiate({
    parent: anchor,
    scale,
    position: vec3.scale([-center[0], -min[1], -center[2]], scale),
  });

  const names = model.animations;
  const match = (pattern: RegExp) => names.find((name) => pattern.test(name));
  const moves: Moves = {
    idle: match(/idle|survey|stand|breath/i),
    walk: match(/walk/i),
    run: match(/run|sprint|gallop/i),
    action: match(/wave|attack|jump|punch|dance/i),
  };

  const hand = findBone(instance, /right[ _.:-]?hand$|hand[ _.:-]r$|(^|[ _.:-])r[ _.:-]hand$/i);
  const hero: Hero = {
    model,
    anchor,
    instance,
    moves,
    head: findBone(instance, /head$/i),
    // Limb IK needs the two bones of the arm above the hand.
    hand: hand?.parent?.parent ? hand : undefined,
    look: undefined,
    reach: undefined,
    yaw: 0,
    turned: false,
    chosen: null,
    acting: false,
  };

  instance.animator?.onFinished(() => (hero.acting = false));
  const first = moves.idle ?? names[0];
  if (first) instance.animator?.play(first);

  clipList.replaceChildren(
    ...names.map((name) => {
      const button = document.createElement("button");
      button.textContent = name;
      button.addEventListener("click", () => {
        hero.chosen = name;
        hero.acting = false;
        instance.animator?.play(name, { restart: true });
        // So that the keyboard goes back to the game.
        button.blur();
      });
      return button;
    }),
  );
  messageText.textContent = [
    ...(names.length ? [] : ["This model has no animations."]),
    ...model.warnings,
  ].join(" · ");
  return hero;
}

const robot = await engine.loadModel("models/robot.glb");
let hero = createHero(robot);

window.addEventListener("dragover", (event) => event.preventDefault());
window.addEventListener("drop", async (event) => {
  event.preventDefault();
  const file = event.dataTransfer?.files[0];
  if (!file) return;
  messageText.textContent = `Loading ${file.name}…`;
  try {
    const model = await engine.loadModel(file);
    const previous = hero;
    previous.anchor.destroy();
    if (previous.model !== robot) previous.model.destroy();
    hero = createHero(model);
  } catch (error) {
    messageText.textContent = error instanceof Error ? error.message : String(error);
  }
});

// ----- game loop -----------------------------------------------------------

const orbit = { yaw: 0.35, pitch: 0.22, distance: 5 };
let lookOn = true;
let reachOn = true;

function move(dt: number) {
  const { input } = engine;
  const side = input.axis(["KeyA", "ArrowLeft"], ["KeyD", "ArrowRight"]);
  const ahead = input.axis(["KeyS", "ArrowDown"], ["KeyW", "ArrowUp"]);
  const moving = side !== 0 || ahead !== 0;
  const running = input.isDown("ShiftLeft") || input.isDown("ShiftRight");
  const { moves, anchor } = hero;
  const animator = anchor.alive ? hero.instance.animator : null;

  if (moving) {
    hero.chosen = null;
    hero.acting = false;
    const x = Math.cos(orbit.yaw) * side - Math.sin(orbit.yaw) * ahead;
    const z = -Math.sin(orbit.yaw) * side - Math.cos(orbit.yaw) * ahead;
    const length = Math.hypot(x, z);
    const speed = running ? RUN_SPEED : WALK_SPEED;
    anchor.translate([(x / length) * speed * dt, 0, (z / length) * speed * dt]);
    // Turn the short way toward the direction of travel. Models face +Z.
    const turn = Math.atan2(x, z) - hero.yaw;
    hero.yaw += Math.atan2(Math.sin(turn), Math.cos(turn)) * (1 - Math.exp(-12 * dt));
    anchor.setEuler(0, hero.yaw, 0);
  }

  if (input.wasPressed("KeyE") && moves.action && !moving) {
    hero.acting = true;
    hero.chosen = null;
    animator?.play(moves.action, { loop: false, fade: 0.15, restart: true });
  }

  if (animator && !hero.acting && !hero.chosen) {
    const gait = running ? (moves.run ?? moves.walk) : (moves.walk ?? moves.run);
    const clip = moving ? gait : moves.idle;
    // Without a run clip, hurry the walk.
    const speed = moving && running && !moves.run ? RUN_SPEED / WALK_SPEED / 1.5 : 1;
    if (clip) animator.play(clip, { fade: 0.25, speed });
    else if (!moving) animator.stop({ fade: 0.25 });
  }
}

/** Puts the orb where the mouse points, in a plane just in front of the character. */
function moveOrb() {
  const { input, camera } = engine;
  if (input.isMouseDown(0)) return;
  if (input.mouseDelta.x === 0 && input.mouseDelta.y === 0) return;
  const ray = camera.screenRay(input.mouse.x, input.mouse.y);
  const normal = camera.forward;
  const toCamera = vec3.normalize([-normal[0], 0, -normal[2]]);
  const through = vec3.add(vec3.add(hero.anchor.position, [0, 1.3, 0]), vec3.scale(toCamera, 0.45));
  const facing = vec3.dot(ray.direction, normal);
  if (facing <= 0.01) return;
  const distance = vec3.dot(vec3.sub(through, ray.origin), normal) / facing;
  const point = vec3.add(ray.origin, vec3.scale(ray.direction, distance));
  orb.position = [point[0], Math.max(0.1, point[1]), point[2]];
}

const approach = (value: number, goal: number, dt: number) =>
  value + (goal - value) * (1 - Math.exp(-6 * dt));

/** Fades IK in only while the orb is somewhere the body could plausibly reach. */
function applyIK(dt: number) {
  if (engine.input.wasPressed("KeyL")) lookOn = !lookOn;
  if (engine.input.wasPressed("KeyH")) reachOn = !reachOn;
  const target = orb.position;
  const forward: Vec3 = [Math.sin(hero.yaw), 0, Math.cos(hero.yaw)];

  if (hero.head) {
    hero.look ??= engine.createAimIK(hero.head, {
      target: orb,
      weight: 0,
      maxAngle: 1.1,
      forward: [0, 0, hero.turned ? -1 : 1],
    });
    const toOrb = vec3.normalize(vec3.sub(target, hero.head.worldPosition));
    const goal = lookOn && vec3.dot(toOrb, forward) > -0.2 ? 1 : 0;
    hero.look.weight = approach(hero.look.weight, goal, dt);
  }

  const { hand } = hero;
  if (hand?.parent?.parent) {
    hero.reach ??= engine.createLimbIK(hand, { target: orb, weight: 0 });
    const shoulder = hand.parent.parent.worldPosition;
    const arm =
      vec3.distance(shoulder, hand.parent.worldPosition) +
      vec3.distance(hand.parent.worldPosition, hand.worldPosition);
    const away = vec3.sub(target, shoulder);
    const close = vec3.length(away) < arm * 1.35;
    const inFront = vec3.dot(vec3.normalize(away), forward) > -0.35;
    const goal = reachOn && close && inFront ? 1 : 0;
    hero.reach.weight = approach(hero.reach.weight, goal, dt);
    // Keep the elbow down, back and out to the character's right.
    const right: Vec3 = [-forward[2], 0, forward[0]];
    hero.reach.pole = vec3.add(
      shoulder,
      vec3.add(vec3.scale(right, 0.8), vec3.add(vec3.scale(forward, -0.5), [0, -1, 0])),
    );
  }
}

/** Turns a model around, for those that walk backwards. */
function turnAround() {
  hero.turned = !hero.turned;
  const { instance } = hero;
  const [x, y, z] = instance.position;
  instance.position = [-x, y, -z];
  instance.rotate([0, 1, 0], Math.PI);
  // The head's forward direction changed, so set that constraint up again.
  hero.look?.destroy();
  hero.look = undefined;
}

function moveCamera() {
  const { input, camera } = engine;
  if (input.isMouseDown(0) || input.isMouseDown(2)) {
    orbit.yaw -= input.mouseDelta.x * 0.006;
    orbit.pitch = Math.min(1.3, Math.max(0.02, orbit.pitch + input.mouseDelta.y * 0.005));
  }
  orbit.distance = Math.min(18, Math.max(2, orbit.distance * Math.exp(input.wheelDelta * 0.001)));
  const focus = vec3.add(hero.anchor.position, [0, HEIGHT * 0.55, 0]);
  const flat = Math.cos(orbit.pitch) * orbit.distance;
  camera.position = vec3.add(focus, [
    Math.sin(orbit.yaw) * flat,
    Math.sin(orbit.pitch) * orbit.distance,
    Math.cos(orbit.yaw) * flat,
  ]);
  camera.lookAt(focus);
}

engine.run(({ dt }) => {
  if (engine.input.wasPressed("KeyF")) turnAround();
  move(dt);
  moveCamera();
  moveOrb();
  applyIK(dt);

  const current = hero.instance.animator?.current ?? null;
  for (const button of clipList.querySelectorAll("button")) {
    button.setAttribute("aria-pressed", String(button.textContent === current));
  }
  const state = (on: boolean, bone: Entity | undefined) =>
    bone ? (on ? "on" : "off") : "no matching bone";
  statusText.textContent =
    `Playing: ${current ?? "nothing"} · Look: ${state(lookOn, hero.head)} · ` +
    `Reach: ${state(reachOn, hero.hand)}`;
});

// Handy in the browser console, and used by the smoke test.
Object.assign(window, {
  character: {
    engine,
    orb,
    get hero() {
      return hero;
    },
  },
});
