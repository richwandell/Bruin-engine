/** The world map in the corner of the screen, painted from the terrain. */
import type { Vec3 } from "game-engine";
import { clamp, mix } from "./noise";
import { SEA, type Terrain } from "./terrain";

const EXTENT = 78;

export function createMap(canvas: HTMLCanvasElement, terrain: Terrain) {
  const size = canvas.width;
  const context = canvas.getContext("2d")!;
  const land = document.createElement("canvas");
  land.width = land.height = size;
  const image = new ImageData(size, size);
  const colors = [
    [104, 172, 62],
    [152, 134, 112],
    [236, 210, 150],
    [182, 136, 86],
  ];
  for (let j = 0; j < size; j++) {
    for (let i = 0; i < size; i++) {
      const x = (i / size) * EXTENT * 2 - EXTENT;
      const z = (j / size) * EXTENT * 2 - EXTENT;
      const height = terrain.heightAt(x, z);
      let color: number[];
      if (height < SEA) {
        const depth = clamp(-height / 4);
        color = [mix(86, 28, depth), mix(190, 108, depth), mix(206, 168, depth)];
      } else {
        const weights = terrain.surfaceAt(x, z);
        // Higher is lighter, and slopes facing north-west catch the light.
        const [nx, , nz] = terrain.normalAt(x, z);
        const shade = 0.82 + clamp(height / 24) * 0.45 - (nx + nz) * 0.2;
        color = [0, 1, 2].map(
          (c) => colors.reduce((sum, layer, k) => sum + layer[c]! * weights[k]!, 0) * shade,
        );
      }
      image.data.set([color[0]!, color[1]!, color[2]!, 255], (j * size + i) * 4);
    }
  }
  land.getContext("2d")!.putImageData(image, 0, 0);

  const place = ([x, , z]: Vec3): [number, number] => [
    ((x + EXTENT) / (EXTENT * 2)) * size,
    ((z + EXTENT) / (EXTENT * 2)) * size,
  ];
  return function draw(player: Vec3, yaw: number, acorns: Vec3[]): void {
    context.clearRect(0, 0, size, size);
    context.drawImage(land, 0, 0);
    context.fillStyle = "#ffd21f";
    context.strokeStyle = "#5a3a00";
    context.lineWidth = 1.5;
    for (const acorn of acorns) {
      context.beginPath();
      context.arc(...place(acorn), 3.6, 0, Math.PI * 2);
      context.fill();
      context.stroke();
    }
    context.save();
    context.translate(...place(player));
    context.rotate(-yaw + Math.PI);
    context.beginPath();
    context.moveTo(0, -9);
    context.lineTo(6, 6);
    context.lineTo(0, 3);
    context.lineTo(-6, 6);
    context.closePath();
    context.fillStyle = "#fff";
    context.strokeStyle = "#c2410c";
    context.lineWidth = 2;
    context.fill();
    context.stroke();
    context.restore();
  };
}
