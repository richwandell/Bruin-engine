// The hand the Hands screen drives: the WebXR project's generic hand, which
// setup.mjs gives the standard hand's bones (see hands.mjs).

import type { Engine, Entity } from "bruin-engine";

export interface TestHand {
  wrist: Entity;
  destroy(): void;
}

/** Loads a hand with its fingers up, palm toward +Z and wrist at the origin. */
export async function loadTestHand(engine: Engine, side: "left" | "right"): Promise<TestHand> {
  const url = new URL(`hands/${side}.glb`, document.baseURI);
  const model = await engine.loadModel(url).catch(() => {
    throw new Error("The hand model is missing. Run: npm run assets -w bruin-studio");
  });
  const root = engine.spawn();
  model.instantiate({ parent: root });
  // The files' fingers hang down, and each palm faces the other hand.
  root.setEuler(Math.PI, side === "right" ? Math.PI / 2 : -Math.PI / 2, 0);
  root.scale = 1.7;
  const wrist = root.find(side === "right" ? "RightHand" : "LeftHand")!;
  const [x, y, z] = wrist.worldPosition;
  root.position = [-x, -y, -z];
  const paint = (entity: Entity) => {
    entity.material?.set({ color: "#d59a78", roughness: 0.6 });
    entity.children.forEach(paint);
  };
  paint(root);
  return {
    wrist,
    destroy() {
      root.destroy();
      model.destroy();
    },
  };
}
