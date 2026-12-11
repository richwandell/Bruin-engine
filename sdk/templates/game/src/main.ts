import { Engine } from "bruin-engine";

const engine = await Engine.create(document.querySelector<HTMLCanvasElement>("#game")!);

engine.environment.setSky({}).setFog({ near: 40, far: 120 });

engine.spawn({
  mesh: engine.createPlane({ width: 40, depth: 40 }),
  material: engine.createMaterial({ color: "#6a9a4c", roughness: 0.9 }),
});
// The plane has no thickness, so physics gets a slab just beneath it.
engine.spawn({
  position: [0, -0.5, 0],
  body: { type: "static", shape: { type: "box", size: [40, 1, 40] } },
});

const player = engine.spawn({ position: [0, 1, 0] }); // position is at the feet
engine.spawn({
  parent: player,
  mesh: engine.createBox({ width: 0.7, height: 1.4, depth: 0.7 }),
  position: [0, 0.7, 0],
});
const body = engine.createCharacter(player, { radius: 0.35, height: 1.4 });

engine.camera.position = [0, 6, 12];

engine.run(() => {
  const { input } = engine;
  const [, vy] = body.velocity;
  const jump = body.grounded && input.wasPressed("Space");
  body.velocity = [
    input.axis(["KeyA", "ArrowLeft"], ["KeyD", "ArrowRight"]) * 5,
    jump ? 7 : vy,
    input.axis(["KeyW", "ArrowUp"], ["KeyS", "ArrowDown"]) * 5,
  ];
  engine.camera.lookAt(player.position);
});
