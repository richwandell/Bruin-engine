// What the inspector shows. No browser or engine here, so that Node tests can
// run it.

/**
 * A rotation as degrees of pitch (X), yaw (Y) and roll (Z), which `setEuler`
 * and a scene file's `degrees` apply as yaw, then pitch, then roll.
 */
export function degrees([x, y, z, w]: readonly [number, number, number, number]): [
  number,
  number,
  number,
] {
  const turn = 180 / Math.PI;
  const sine = Math.min(Math.max(2 * (w * x - y * z), -1), 1);
  if (Math.abs(sine) > 0.99999) {
    // Looking straight up or down, yaw and roll turn about the same axis.
    const yaw = Math.atan2(-2 * (x * z - w * y), 1 - 2 * (y * y + z * z));
    return [Math.asin(sine) * turn, yaw * turn, 0];
  }
  const yaw = Math.atan2(2 * (x * z + w * y), 1 - 2 * (x * x + y * y));
  const roll = Math.atan2(2 * (x * y + w * z), 1 - 2 * (x * x + z * z));
  return [Math.asin(sine) * turn, yaw * turn, roll * turn];
}

/** A number short enough for a field. */
export function short(value: number): string {
  const rounded = Math.round(value * 1000) / 1000;
  return Object.is(rounded, -0) ? "0" : String(rounded);
}
