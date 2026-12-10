/** Courtyard: a level loaded from a scene file, with a little to do in it. */
import { Engine, MeshBuilder, vec3, type SceneInstance } from "bruin-engine";

const canvas = document.querySelector<HTMLCanvasElement>("#game")!;
const hud = document.querySelector<HTMLElement>("#hud")!;
const engine = await Engine.create(canvas);

// Everything in view, and the lights, sky and camera, comes from the file.
const courtyard = await engine.loadScene("scenes/courtyard.scene.json");
let world: SceneInstance = courtyard.instantiate();
const orb = () => world.find("Orb")!;

function reset(): void {
  world.destroy();
  world = courtyard.instantiate({ settings: false });
}

// The camera circles where the file put it, turned by dragging.
const [x, y, z] = engine.camera.position;
const radius = Math.hypot(x, z);
let angle = Math.atan2(x, z);
const home = orb().worldPosition[1];

engine.run(({ dt, time }) => {
  const { input } = engine;
  if (input.isMouseDown(0)) angle -= input.mouseDelta.x * 0.006;
  else angle += dt * 0.04;
  engine.camera.position = [Math.sin(angle) * radius, y, Math.cos(angle) * radius];
  engine.camera.lookAt([0, 1.1, 0]);

  orb().position = [0, home + Math.sin(time * 1.6) * 0.12, 0];

  if (input.wasPressed("KeyR")) reset();
  if (input.wasMousePressed(0)) {
    const hit = engine.pick(input.mouse.x, input.mouse.y);
    // A crate's model hangs under the entity that has the body.
    let entity = hit?.entity;
    while (entity && !/^Crate \d+$/.test(entity.name)) entity = entity.parent ?? undefined;
    if (entity && hit) {
      const away = vec3.normalize(vec3.sub(entity.position, engine.camera.position));
      entity.applyImpulse([away[0] * 6, 7, away[2] * 6], hit.point);
    }
  }
});

hud.textContent = "Click a crate to knock it over. Drag to look around. R resets.";

// For the browser tests.
Object.assign(window, {
  courtyard: { engine, MeshBuilder, scene: courtyard, reset, world: () => world },
});
