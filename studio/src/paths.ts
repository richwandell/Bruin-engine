// Paths within a project. No browser or engine here, so that Node tests can run
// it.

/** A path relative to a file, from the project root. */
export function beside(file: string, relative: string): string {
  const names = file.split("/").slice(0, -1);
  for (const part of relative.split("/")) {
    if (part === "..") {
      if (names.pop() === undefined) throw new Error(`${relative} leads outside the project`);
    } else if (part !== "." && part !== "") {
      names.push(part);
    }
  }
  return names.join("/");
}

export const baseName = (path: string): string => path.split("/").pop()!;

export const isScene = (path: string): boolean => /\.scene\.json$/i.test(path);

export const isModel = (path: string): boolean => /\.(glb|gltf)$/i.test(path);
