// Makes the WebXR project's generic hands (MIT licensed) into hands the engine
// can pose. A headset sets every joint of theirs on its own, so the joints are
// not chained; here each is put under the one before it, with the standard
// hand's names (Index1, ... Index4 at the tip).

const FINGERS = { index: "Index", middle: "Middle", ring: "Ring", pinky: "Little" };

/** Each joint's name in the files, with its new name and its new parent's. */
function chains(side) {
  const wrist = side === "right" ? "RightHand" : "LeftHand";
  const joints = { wrist: [wrist, null] };
  const chain = (names, label) => {
    let parent = wrist;
    names.forEach((name, i) => {
      joints[name] = [`${label}${i + 1}`, parent];
      parent = `${label}${i + 1}`;
    });
  };
  chain(["thumb-metacarpal", "thumb-phalanx-proximal", "thumb-phalanx-distal", "thumb-tip"], "Thumb");
  for (const [finger, label] of Object.entries(FINGERS)) {
    // The bone in the palm stays still: the finger starts at the knuckle.
    joints[`${finger}-finger-metacarpal`] = [`${finger}-metacarpal`, wrist];
    chain(
      ["phalanx-proximal", "phalanx-intermediate", "phalanx-distal", "tip"]
        .map((part) => `${finger}-finger-${part}`),
      label,
    );
  }
  return joints;
}

const multiply = ([ax, ay, az, aw], [bx, by, bz, bw]) => [
  aw * bx + ax * bw + ay * bz - az * by,
  aw * by - ax * bz + ay * bw + az * bx,
  aw * bz + ax * by - ay * bx + az * bw,
  aw * bw - ax * bx - ay * by - az * bz,
];
const undone = ([x, y, z, w]) => [-x, -y, -z, w];
const turned = (q, [x, y, z]) => multiply(multiply(q, [x, y, z, 0]), undone(q)).slice(0, 3);

/** The bytes of a `.glb` with the joints chained. */
export function rigHand(glb, side) {
  const length = glb.readUInt32LE(12);
  const json = JSON.parse(glb.subarray(20, 20 + length).toString("utf8"));
  const joints = chains(side);
  const byName = new Map(json.nodes.map((node, index) => [node.name, { node, index }]));
  for (const name of Object.keys(joints)) {
    const found = byName.get(name);
    if (!found || found.node.children || found.node.scale?.some((s) => Math.abs(s - 1) > 1e-4)) {
      throw new Error(`The ${side} hand is not as expected at "${name}"`);
    }
  }
  // Where each joint was, all of them beside each other under one node.
  const was = new Map(
    Object.entries(joints).map(([old, [name]]) => {
      const { node, index } = byName.get(old);
      const place = {
        index,
        at: node.translation ?? [0, 0, 0],
        rotation: node.rotation ?? [0, 0, 0, 1],
      };
      return [name, place];
    }),
  );
  const holder = json.nodes.find((node) => node.children?.includes(byName.get("wrist").index));
  for (const [old, [name, parent]] of Object.entries(joints)) {
    const { node, index } = byName.get(old);
    node.name = name;
    if (!parent) continue;
    const above = was.get(parent);
    const here = was.get(name);
    const back = undone(above.rotation);
    node.translation = turned(back, here.at.map((v, i) => v - above.at[i]));
    node.rotation = multiply(back, here.rotation);
    holder.children = holder.children.filter((child) => child !== index);
    (json.nodes[above.index].children ??= []).push(index);
  }
  // Rewritten with the same binary part after it.
  let text = Buffer.from(JSON.stringify(json));
  text = Buffer.concat([text, Buffer.alloc((4 - (text.length % 4)) % 4, " ")]);
  const rest = glb.subarray(20 + length);
  const header = Buffer.alloc(20);
  glb.copy(header, 0, 0, 20);
  header.writeUInt32LE(20 + text.length + rest.length, 8);
  header.writeUInt32LE(text.length, 12);
  return Buffer.concat([header, text, rest]);
}
