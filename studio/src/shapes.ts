// Whether a glTF file has shapes (morph targets), told from its description
// without loading the model. No browser or engine here, so that Node tests can
// run it.

interface Description {
  meshes?: { primitives?: { targets?: unknown[] }[] }[];
}

/**
 * A `.glb` keeps its description first, so only that much of even a huge file is
 * read. False for a file that cannot be read.
 */
export async function hasShapes(file: Blob): Promise<boolean> {
  try {
    const header = new DataView(await file.slice(0, 20).arrayBuffer());
    // "glTF" at the start marks the binary form, whose first chunk is the JSON.
    const binary = header.byteLength === 20 && header.getUint32(0, true) === 0x46546c67;
    const text = binary ? file.slice(20, 20 + header.getUint32(12, true)) : file;
    const { meshes = [] } = JSON.parse(await text.text()) as Description;
    return meshes.some((mesh) => mesh.primitives?.some((p) => p.targets?.length));
  } catch {
    return false;
  }
}
