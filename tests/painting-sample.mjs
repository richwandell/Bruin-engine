// One painting that uses everything painting does. smoke.mjs and native.mjs
// both paint it, and must get the same pixels: HASH.

export const HASH = "1302ba6d";

/** Runs in the page, or in the native app: it may use nothing from outside. */
export async function paintSample(engine) {
  const font = await engine.ui.loadFont("bold");
  const stamp = engine.createPainting(40, 40);
  stamp.fillStyle = "hsl(200, 60%, 45%)";
  stamp.beginPath();
  stamp.arc(20, 20, 18, 0, Math.PI * 2);
  stamp.fill();

  const p = engine.createPainting(256, 192);
  const sky = p.createLinearGradient(0, 0, 0, 192);
  sky.addColorStop(0, "#27466b");
  sky.addColorStop(1, "#d9c9a3");
  p.fillStyle = sky;
  p.fillRect(0, 0, 256, 192);

  p.save();
  p.beginPath();
  p.rect(8, 8, 150, 100);
  p.clip();
  p.translate(80, 60);
  p.rotate(0.3);
  p.strokeStyle = "rgba(255, 255, 255, 0.8)";
  p.lineWidth = 7;
  p.lineCap = "round";
  p.lineJoin = "round";
  p.setLineDash([18, 10]);
  p.beginPath();
  p.moveTo(-90, -20);
  p.lineTo(0, 30);
  p.lineTo(90, -30);
  p.stroke();
  p.restore();

  p.shadowColor = "rgba(0, 0, 0, 0.6)";
  p.shadowBlur = 9;
  p.shadowOffsetY = 4;
  p.fillStyle = "#b5532f";
  p.fillRect(170, 20, 60, 44);
  p.shadowColor = "transparent";
  p.shadowOffsetY = 0;

  const glow = p.createRadialGradient(200, 140, 8, 200, 140, 50);
  glow.addColorStop(0, "rgba(255, 220, 120, 1)");
  glow.addColorStop(1, "rgba(255, 220, 120, 0)");
  p.fillStyle = glow;
  p.fillRect(150, 90, 100, 100);

  p.drawImage(stamp, 10, 120);
  p.drawImage(stamp, 10, 10, 20, 20, 56, 120, 40, 40);
  p.strokeStyle = "#102030";
  p.lineWidth = 3;
  p.strokeRect(100.5, 118.5, 40, 44);

  p.font = font;
  p.fontSize = 30;
  p.textAlign = "center";
  p.textBaseline = "middle";
  p.fillStyle = "#fff8e7";
  p.fillText("Painted AVA", 128, 176);

  const texture = engine.createTexture(p, { wrap: "clamp" });
  const { width, height, data } = p.getImageData();
  let hash = 0x811c9dc5;
  for (const byte of data) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
  const result = {
    hash: hash.toString(16),
    size: [width, height],
    wide: p.measureText("Painted AVA").width,
    pixels: Array.from(data),
  };
  texture.destroy();
  stamp.destroy();
  p.destroy();
  font.destroy();
  return result;
}
