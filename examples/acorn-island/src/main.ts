/** Acorn Island: find the twelve golden acorns. */
import { Engine, vec3, type Entity, type Vec3 } from "game-engine";
import { FollowCamera } from "./camera";
import { createMap } from "./map";
import { Player, type Intent } from "./player";
import { createScenery, START } from "./scenery";
import { createTerrain, createWater, MOUNTAIN, SEA } from "./terrain";
import { createTextures } from "./textures";

const element = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const counter = element("count");
const banner = element("banner");
const statsText = element("stats");
const loading = element("loading");

/** Lets the page repaint between slow steps of building the world. */
const breathe = (text: string) => {
  loading.textContent = text;
  return new Promise((resolve) => setTimeout(resolve, 30));
};

const engine = await Engine.create(element<HTMLCanvasElement>("view"), { maxPixelRatio: 1.5 });
engine.gravity = [0, -25, 0];
engine.environment
  .setSky({ top: "#2f77d6", horizon: "#bfe6fb", clouds: 0.55 })
  .setFog({ near: 65, far: 260 })
  .setSun({ direction: [-0.5, -0.72, -0.42], color: "#fff0cc", intensity: 1.25, shadowExtent: 26 })
  .setAmbient({ sky: "#b5d2ff", ground: "#66743c", intensity: 0.68 })
  .setWind({ direction: [0.85, 0.4], strength: 0.85 });

await breathe("Painting textures…");
const textures = createTextures(engine);
const materials = {
  terrain: engine.createMaterial({
    terrain: {
      layers: [textures.grass, textures.rock, textures.sand, textures.dirt],
      scale: 0.24,
    },
  }),
  water: engine.createMaterial({
    water: { shallow: "#46cfc4", deep: "#0b4f86", waveHeight: 0.36, foam: 0.85 },
  }),
};

await breathe("Raising the island…");
const terrain = createTerrain(engine, materials.terrain);
createWater(engine, terrain, materials.water);

await breathe("Growing grass and trees…");
const scenery = createScenery(engine, terrain, textures, materials);

await breathe("Waking the squirrel…");
const [squirrel, acorn, golden] = await Promise.all([
  engine.loadModel("models/squirrel.glb"),
  engine.loadModel("models/acorn.glb"),
  engine.loadModel("models/acorn.glb"),
]);
golden.materials.forEach((material, i) =>
  material.set({
    color: i === 0 ? "#ffd338" : "#e8a317",
    metallic: 0.75,
    roughness: 0.28,
    emissive: "#8a5a00",
  }),
);

const player = new Player(engine, terrain, materials.water, squirrel, acorn, START);
const camera = new FollowCamera(engine, terrain, player);
const drawMap = createMap(element<HTMLCanvasElement>("map"), terrain);

// ----- golden acorns ---------------------------------------------------------

interface Prize {
  entity: Entity;
  at: () => Vec3;
}
const prizes: Prize[] = scenery.acorns.map((spot) => ({
  at: typeof spot === "function" ? spot : () => spot,
  entity: golden.instantiate({
    scale: 1.7,
    light: { color: "#ffcf5a", intensity: 2.5, range: 4.5 },
  }),
}));
const total = prizes.length;
let found = 0;

let bannerTime = 0;
function announce(text: string, seconds = 2.6) {
  banner.textContent = text;
  banner.classList.add("show");
  bannerTime = seconds;
}

function updatePrizes(time: number) {
  const body = vec3.add(player.position, [0, 0.55, 0]);
  for (let i = prizes.length - 1; i >= 0; i--) {
    const { entity, at } = prizes[i]!;
    const spot = at();
    entity.position = vec3.add(spot, [0, Math.sin(time * 2.4 + i) * 0.14, 0]);
    entity.setEuler(0, time * 1.9 + i, 0.18);
    if (vec3.distance(body, entity.position) > 0.95) continue;
    entity.destroy();
    prizes.splice(i, 1);
    found++;
    counter.textContent = `${found} / ${total}`;
    announce(
      found === total
        ? "Every golden acorn is yours. Winter will be cosy!"
        : `Golden acorn! ${total - found} to go`,
      found === total ? 8 : 2.6,
    );
  }
}
counter.textContent = `0 / ${total}`;

// ----- places ----------------------------------------------------------------

const PLACES: [string, (p: Vec3) => boolean][] = [
  ["Sky Island", ([x, y]) => x < -50.5 && y > 15.5],
  ["Acorn Peak", ([x, y, z]) => y > 19 && Math.hypot(x - MOUNTAIN.x, z - MOUNTAIN.z) < 10],
  ["Spiral Trail", ([x, y, z]) => y > 5 && Math.hypot(x - MOUNTAIN.x, z - MOUNTAIN.z) < 20],
  ["Sunny Ledge", ([x, y, z]) => y > 11.5 && Math.hypot(x + 31, z + 29) < 14],
  ["Oak Terrace", ([x, y, z]) => y > 6 && x < 2 && z < 0],
  ["East Knoll", ([x, y, z]) => y > 5 && Math.hypot(x - 37, z - 16) < 13],
  ["Mirror Lake", ([x, , z]) => Math.hypot((x + 5) / 14, (z - 22) / 10.5) < 1],
  ["Sandy Shore", ([x, y, z]) => y < 1.15 && Math.hypot(x, z) > 49],
  ["Clover Meadow", ([, y, z]) => y < 3.5 && z > 8],
];
let place = "";

// ----- game loop -------------------------------------------------------------

function readIntent(): Intent {
  const { input } = engine;
  const side = input.axis(["KeyA", "ArrowLeft"], ["KeyD", "ArrowRight"]);
  const ahead = input.axis(["KeyS", "ArrowDown"], ["KeyW", "ArrowUp"]);
  // Directions are relative to the camera.
  const x = Math.cos(camera.yaw) * side - Math.sin(camera.yaw) * ahead;
  const z = -Math.sin(camera.yaw) * side - Math.cos(camera.yaw) * ahead;
  const length = Math.hypot(x, z) || 1;
  return {
    move: [x / length, z / length],
    run: input.isDown("ShiftLeft") || input.isDown("ShiftRight"),
    jumpPressed: input.wasPressed("Space"),
    jumpHeld: input.isDown("Space"),
  };
}

const gusts = [0.55, 0.85, 1.35];
let gust = 1;
let frames = 0;
let sinceStats = 0;

engine.run(({ dt }) => {
  const { input } = engine;
  const time = engine.time;
  if (input.wasPressed("KeyC")) camera.recenter();
  if (input.wasPressed("KeyR")) player.respawn();
  if (input.wasPressed("KeyG")) {
    gust = (gust + 1) % gusts.length;
    engine.environment.setWind({ strength: gusts[gust] });
    announce(["A gentle breeze", "A fresh wind", "A blustery day"][gust]!, 1.5);
  }

  scenery.update(time);
  player.update(dt, readIntent(), scenery.bouncy);
  camera.update(dt);
  updatePrizes(time);

  const here = PLACES.find(([, inside]) => inside(player.position))?.[0] ?? "";
  if (here && here !== place && player.body.grounded && bannerTime <= 0) {
    place = here;
    announce(here, 1.8);
  }
  bannerTime -= dt;
  if (bannerTime <= 0) banner.classList.remove("show");

  drawMap(
    player.position,
    player.yaw,
    prizes.map((p) => p.entity.position),
  );

  frames++;
  sinceStats += dt;
  if (sinceStats >= 0.5) {
    const { drawCalls, triangles } = engine.stats;
    statsText.textContent =
      `${Math.round(frames / sinceStats)} fps · ${drawCalls} draws · ` +
      `${Math.round(triangles / 1000)}k tris`;
    frames = 0;
    sinceStats = 0;
  }
});

loading.remove();
announce("Acorn Island", 3);

// Handy in the browser console, and used by the smoke test.
Object.assign(window, {
  island: {
    engine,
    player,
    camera,
    terrain,
    scenery,
    prizes,
    materials,
    sea: SEA,
    get found() {
      return found;
    },
  },
});
