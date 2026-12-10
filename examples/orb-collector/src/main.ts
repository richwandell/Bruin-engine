/** Orb Collector: a small game that exercises most of the engine's API. */
import {
  Engine,
  vec3,
  type Entity,
  type Model,
  type ModelInstanceOptions,
  type Vec3,
} from "bruin-engine";

const RADIUS = 0.6;
const ACCELERATION = 28;
const MAX_SPEED = 9;
const JUMP_SPEED = 6.5;
const ARENA = 18;
const COINS = 12;

const engine = await Engine.create(document.getElementById("game") as HTMLCanvasElement);
engine.gravity = [0, -16, 0];
engine.environment
  .setBackground("#27324a")
  .setFog({ near: 30, far: 65 })
  .setSun({ direction: [-0.5, -1, -0.35], color: "#fff1d6", intensity: 1.1, shadowExtent: 24 })
  .setAmbient({ sky: "#9db4e8", ground: "#4a3d33", intensity: 0.55 });

// ----- resources, shared by every restart ----------------------------------

const [crateModel, treeModel] = await Promise.all([
  engine.loadModel("models/crate.glb"),
  engine.loadModel("models/tree.glb"),
]);

function checkerboard() {
  const data = new Uint8Array([
    // 2×2 RGBA pixels
    ...[214, 218, 226, 255], ...[168, 175, 190, 255],
    ...[168, 175, 190, 255], ...[214, 218, 226, 255],
  ]);
  return engine.createTexture({ width: 2, height: 2, data }, { filter: "nearest" });
}

const meshes = {
  floor: engine.createPlane({ width: ARENA * 2, depth: ARENA * 2 }),
  box: engine.createBox(),
  ball: engine.createSphere({ radius: RADIUS }),
  stripe: engine.createTorus({ radius: RADIUS, tube: 0.07 }),
  coin: engine.createTorus({ radius: 0.45, tube: 0.13 }),
  pillar: engine.createCylinder({ radiusTop: 0.35, radiusBottom: 0.5, height: 3 }),
  orb: engine.createSphere({ radius: 0.35 }),
  glass: engine.createCylinder({ radiusTop: 1.4, radiusBottom: 1.4, height: 2.5 }),
};

const materials = {
  floor: engine.createMaterial({
    color: "#b4b9c8",
    texture: checkerboard(),
    textureRepeat: [ARENA / 2, ARENA / 2],
    roughness: 0.9,
  }),
  wall: engine.createMaterial({ color: "#5b6785", roughness: 0.8 }),
  player: engine.createMaterial({ color: "#e8484f", roughness: 0.3 }),
  stripe: engine.createMaterial({ color: "#f4f4f4", roughness: 0.3 }),
  coin: engine.createMaterial({
    color: "#ffcc33",
    metallic: 0.9,
    roughness: 0.25,
    emissive: "#664400",
  }),
  highlight: engine.createMaterial({ color: "#6fe3c1", roughness: 0.5 }),
  pillar: engine.createMaterial({ color: "#c9ccd6", roughness: 0.6 }),
  glass: engine.createMaterial({
    color: "#8fd4ff",
    opacity: 0.35,
    roughness: 0.1,
    doubleSided: true,
  }),
};

// ----- what is written over the game ---------------------------------------

// Drawn by the engine, so that it is there in the browser and natively alike.
const [regular, bold] = await Promise.all([
  engine.ui.loadFont("regular"),
  engine.ui.loadFont("bold"),
]);
const hud = { score: "", stats: "", message: "" };
const HELP = [
  "WASD / arrows: roll · Space: jump · R: restart",
  "Drag: orbit · Scroll: zoom · Click: shove a crate",
  "Drop a .glb file here to add it to the game",
].join("\n");

function panel(x: number, y: number, width: number, height: number) {
  engine.ui.box({ x, y, width, height, color: "#000000", opacity: 0.45, radius: 8 });
}

function drawHud() {
  const { ui } = engine;
  const text = { font: regular, size: 14, maxWidth: 480 };
  const title = { font: bold, size: 20, maxWidth: 480 };
  const body = hud.message ? `${HELP}\n${hud.message}` : HELP;
  const head = ui.measure(hud.score, title);
  const rest = ui.measure(body, text);
  panel(12, 12, Math.max(head.width, rest.width) + 28, head.height + rest.height + 20);
  ui.text(hud.score, { ...title, x: 26, y: 20, color: "#eeeeff" });
  ui.text(body, { ...text, x: 26, y: 22 + head.height, color: "#eeeeff" });

  if (!hud.stats) return;
  const { width, height } = ui.measure(hud.stats, text);
  const left = ui.width - width - 40;
  panel(left, 12, width + 28, height + 16);
  ui.text(hud.stats, { ...text, x: left + 14, y: 20, color: "#eeeeff" });
}

// ----- level ---------------------------------------------------------------

interface Level {
  root: Entity[];
  /** Models dropped onto the window, freed with the level. */
  dropped: Model[];
  player: Entity;
  coins: Entity[];
  collected: number;
  startTime: number;
  finished: boolean;
}

function buildLevel(): Level {
  const root: Entity[] = [];
  const spawn: Engine["spawn"] = (options) => {
    const entity = engine.spawn(options);
    root.push(entity);
    return entity;
  };

  const place = (model: Model, options: ModelInstanceOptions) => {
    root.push(model.instantiate(options));
  };

  spawn({ name: "floor", mesh: meshes.floor, material: materials.floor });
  // The floor you see is a flat plane; the floor you hit is a thick box.
  spawn({
    position: [0, -1, 0],
    body: { type: "static", shape: { type: "box", size: [ARENA * 2, 2, ARENA * 2] } },
  });

  for (const [x, z] of [[1, 0], [-1, 0], [0, 1], [0, -1]] as const) {
    const size: Vec3 = x === 0 ? [ARENA * 2 + 1, 1.5, 1] : [1, 1.5, ARENA * 2 + 1];
    spawn({
      mesh: meshes.box,
      material: materials.wall,
      position: [x * ARENA, 0.75, z * ARENA],
      scale: size,
      body: { type: "static", shape: { type: "box", size } },
    });
  }

  const player = spawn({
    name: "player",
    mesh: meshes.ball,
    material: materials.player,
    position: [0, 2, 8],
    body: {
      shape: { type: "sphere", radius: RADIUS },
      mass: 3,
      friction: 0.9,
      restitution: 0.25,
    },
  });
  // A child entity, so that you can see the ball roll.
  spawn({ parent: player, mesh: meshes.stripe, material: materials.stripe });

  // A pyramid of crates.
  for (let row = 0; row < 4; row++) {
    for (let i = 0; i < 4 - row; i++) {
      place(crateModel, {
        name: "crate",
        position: [(i - (3 - row) / 2) * 1.05, 0.5 + row, -3],
        body: { shape: { type: "box", size: [1, 1, 1] }, mass: 0.8, friction: 0.7 },
      });
    }
  }

  const lamps: [number, number, string][] = [
    [-10, -10, "#ff5a7a"],
    [10, -10, "#4ab8ff"],
    [-10, 10, "#7dff8a"],
    [10, 10, "#c78bff"],
  ];
  for (const [x, z, color] of lamps) {
    spawn({
      mesh: meshes.pillar,
      material: materials.pillar,
      position: [x, 1.5, z],
      body: { type: "static", shape: { type: "box", size: [0.8, 3, 0.8] } },
    });
    spawn({
      mesh: meshes.orb,
      material: engine.createMaterial({ color, unlit: true }),
      position: [x, 3.4, z],
      castShadow: false,
      light: { color, intensity: 18, range: 12 },
    });
  }

  spawn({
    mesh: meshes.glass,
    material: materials.glass,
    position: [9, 1.25, 0],
    body: { type: "static", shape: { type: "box", size: [2.4, 2.5, 2.4] } },
  });

  const trees: [number, number][] = [
    [-15, -5],
    [-15.5, 5],
    [15, -5.5],
    [15.5, 4.5],
    [-4, -15.5],
    [6, -15.5],
  ];
  trees.forEach(([x, z], i) => {
    place(treeModel, {
      position: [x, 0, z],
      euler: [0, i * 1.7, 0],
      scale: 1 + (i % 3) * 0.15,
      body: { type: "static", shape: { type: "box", size: [0.7, 4, 0.7] } },
    });
  });

  const level: Level = {
    root,
    dropped: [],
    player,
    coins: [],
    collected: 0,
    startTime: performance.now(),
    finished: false,
  };

  for (let i = 0; i < COINS; i++) {
    const angle = (i / COINS) * Math.PI * 2;
    const distance = i % 2 === 0 ? 13 : 6.5;
    const coin = spawn({
      name: "coin",
      mesh: meshes.coin,
      material: materials.coin,
      position: [Math.cos(angle) * distance, 0.8, Math.sin(angle) * distance],
      body: { type: "static", sensor: true, shape: { type: "sphere", radius: 0.5 } },
    });
    coin.onCollision(({ other, started }) => {
      if (!started || other !== player) return;
      coin.destroy();
      level.collected++;
      showScore(level);
    });
    level.coins.push(coin);
  }

  showScore(level);
  return level;
}

function showScore(level: Level) {
  if (level.collected === COINS) {
    level.finished = true;
    const seconds = (performance.now() - level.startTime) / 1000;
    hud.score = `All collected in ${seconds.toFixed(1)}s! Press R to play again`;
  } else {
    hud.score = `Coins: ${level.collected} / ${COINS}`;
  }
}

function destroyLevel(level: Level) {
  for (const entity of level.root) {
    // Lamp materials are created per level, so free them with it.
    if (entity.alive && entity.material?.options.unlit) entity.material.destroy();
    entity.destroy();
  }
  for (const model of level.dropped) model.destroy();
}

// ----- game loop -----------------------------------------------------------

const orbit = { yaw: 0, pitch: 0.55, distance: 13 };
let focus: Vec3 = [0, 1, 8];
let drag = 0;
let level = buildLevel();
let statsTimer = 0;
let frames = 0;

function movePlayer(dt: number) {
  const { player } = level;
  const { input } = engine;
  const side = input.axis(["KeyA", "ArrowLeft"], ["KeyD", "ArrowRight"]);
  const ahead = input.axis(["KeyS", "ArrowDown"], ["KeyW", "ArrowUp"]);

  const forward: Vec3 = [-Math.sin(orbit.yaw), 0, -Math.cos(orbit.yaw)];
  const right: Vec3 = [Math.cos(orbit.yaw), 0, -Math.sin(orbit.yaw)];
  const wish = vec3.normalize(vec3.add(vec3.scale(forward, ahead), vec3.scale(right, side)));

  let [vx, vy, vz] = player.velocity;
  if (side !== 0 || ahead !== 0) {
    vx += wish[0] * ACCELERATION * dt;
    vz += wish[2] * ACCELERATION * dt;
    const speed = Math.hypot(vx, vz);
    if (speed > MAX_SPEED) {
      vx *= MAX_SPEED / speed;
      vz *= MAX_SPEED / speed;
    }
  } else {
    const damping = Math.exp(-2.5 * dt);
    vx *= damping;
    vz *= damping;
  }

  if (input.wasPressed("Space")) {
    const ground = engine.raycast(player.position, [0, -1, 0], {
      maxDistance: RADIUS + 0.15,
      ignore: player,
    });
    if (ground) vy = JUMP_SPEED;
  }
  player.velocity = [vx, vy, vz];
  // Spin to match, so that it rolls without skidding.
  player.angularVelocity = [vz / RADIUS, 0, -vx / RADIUS];

  if (player.position[1] < -10) {
    player.position = [0, 2, 8];
    player.velocity = [0, 0, 0];
  }
}

function moveCamera(dt: number) {
  const { input, camera } = engine;
  if (input.wasMousePressed()) drag = 0;
  if (input.isMouseDown(0) || input.isMouseDown(2)) {
    drag += Math.abs(input.mouseDelta.x) + Math.abs(input.mouseDelta.y);
    orbit.yaw -= input.mouseDelta.x * 0.006;
    orbit.pitch = Math.min(1.4, Math.max(0.12, orbit.pitch + input.mouseDelta.y * 0.005));
  }
  orbit.distance = Math.min(30, Math.max(5, orbit.distance * Math.exp(input.wheelDelta * 0.001)));

  focus = vec3.lerp(focus, level.player.position, 1 - Math.exp(-8 * dt));
  const flat = Math.cos(orbit.pitch) * orbit.distance;
  camera.position = vec3.add(focus, [
    Math.sin(orbit.yaw) * flat,
    Math.sin(orbit.pitch) * orbit.distance,
    Math.cos(orbit.yaw) * flat,
  ]);
  camera.lookAt(focus);
}

/** A click that did not turn into a drag shoves whatever is under the cursor. */
function shove() {
  const { input } = engine;
  if (!input.wasMouseReleased(0) || drag > 6) return;
  const hit = engine.pick(input.mouse.x, input.mouse.y);
  // The ray hits a model's mesh; the physics body is on its root.
  let crate = hit?.entity ?? null;
  while (crate && crate.name !== "crate") crate = crate.parent;
  if (!hit || !crate) return;
  const push = vec3.normalize(vec3.sub(hit.point, engine.camera.position));
  hit.entity.material = materials.highlight;
  // Pushing where it was clicked sends the crate tumbling.
  crate.applyImpulse(vec3.add(vec3.scale(push, 6), [0, 4, 0]), hit.point);
}

// ----- drag and drop your own models ---------------------------------------

/** Loads a model and stands it in front of the player, three units across. */
async function addModel(file: File) {
  hud.message = `Loading ${file.name}…`;
  try {
    const model = await engine.loadModel(file);
    const { size, center, min } = model.bounds;
    const scale = 3 / (Math.max(...size) || 1);
    const ahead: Vec3 = [-Math.sin(orbit.yaw) * 4, 0, -Math.cos(orbit.yaw) * 4];
    const [x, , z] = vec3.add(level.player.position, ahead);
    const anchor = engine.spawn({ position: [x, 0, z] });
    // Offset so that the model is centered and stands on the floor.
    const instance = model.instantiate({
      parent: anchor,
      scale,
      position: vec3.scale([-center[0], -min[1], -center[2]], scale),
    });
    const [firstClip] = model.animations;
    if (firstClip) instance.animator?.play(firstClip);
    level.root.push(anchor);
    level.dropped.push(model);
    hud.message = [`Added ${file.name}`, ...model.warnings].join(" · ");
  } catch (error) {
    hud.message = error instanceof Error ? error.message : String(error);
  }
}

window.addEventListener("dragover", (event) => event.preventDefault());
window.addEventListener("drop", (event) => {
  event.preventDefault();
  const file = event.dataTransfer?.files[0];
  if (file) void addModel(file);
});

engine.run(({ dt, time }) => {
  if (engine.input.wasPressed("KeyR")) {
    destroyLevel(level);
    level = buildLevel();
  }
  movePlayer(dt);
  moveCamera(dt);
  shove();
  level.coins.forEach((coin, i) => {
    if (coin.alive) coin.setEuler(Math.PI / 2, time * 2 + i, 0);
  });

  frames++;
  statsTimer += dt;
  if (statsTimer >= 0.5) {
    const { drawCalls, triangles, entities } = engine.stats;
    hud.stats =
      `${Math.round(frames / statsTimer)} fps · ${drawCalls} draws · ` +
      `${triangles.toLocaleString()} tris · ${entities} entities`;
    frames = 0;
    statsTimer = 0;
  }
  drawHud();
});

// Handy in the browser console, and used by the smoke test.
Object.assign(window, {
  game: {
    engine,
    hud,
    get level() {
      return level;
    },
  },
});
