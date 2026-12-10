// Line icons on a 24 unit grid, drawn with the current text color.

const PATHS = {
  folder: "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  file: "M7 3h7l5 5v11a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM14 3v5h5",
  code: "M9 8l-4 4 4 4M15 8l4 4-4 4",
  scene: "M12 3l9 5-9 5-9-5zM3 12.5l9 5 9-5M3 17l9 5 9-5",
  cube: "M12 3l8 4.5v9L12 21l-8-4.5v-9zM4.3 7.7L12 12l7.7-4.3M12 12v9",
  mesh: "M12 4l9 16H3zM12 4v16M7.5 12h9",
  group: "M4 8V5a1 1 0 0 1 1-1h3M16 4h3a1 1 0 0 1 1 1v3M20 16v3a1 1 0 0 1-1 1h-3M8 20H5a1 1 0 0 1-1-1v-3",
  bone: "M8.5 15.5l7-7M15.5 8.5a2.5 2.5 0 1 1 2-4 2.5 2.5 0 1 1 2 4 2.500 2.5 0 0 1-4 0zM8.500 15.500a2.500 2.500 0 1 1-4 0 2.500 2.500 0 1 1 2-4 2.500 2.500 0 0 1 2 4z",
  light:
    "M9 18h6M10 21h4M12 3a6 6 0 0 1 3.5 10.9c-.6.5-1 1.2-1 2V16h-5v-.100c0-.8-.4-1.5-1-2A6 6 0 0 1 12 3z",
  sun: "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.500 1.500M17.500 17.500L19 19M19 5l-1.500 1.500M6.500 17.500L5 19",
  camera: "M3 8a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2zM15 10.500l6-3.500v10l-6-3.500",
  physics:
    "M12 11a1 1 0 1 0 0 2 1 1 0 0 0 0-2zM12 8c5 0 9 1.8 9 4s-4 4-9 4-9-1.800-9-4 4-4 9-4zM8.500 10c2.500-4.300 6-6.800 7.900-5.700s1.600 5.400-.9 9.700-6 6.800-7.900 5.700-1.600-5.400.9-9.700z",
  image: "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM3 16l5-5 5 5 3-3 5 5M15.500 8.500h.010",
  audio: "M9 18V6l11-2v12M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM20 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
  video: "M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2zM10 9l5 3-5 3z",
  face: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8.500 10h.010M15.500 10h.010M8.500 14.500c1 1.300 2.200 2 3.500 2s2.500-.7 3.500-2",
  play: "M8 5.500l11 6.500-11 6.500z",
  pause: "M8 5v14M16 5v14",
  stop: "M6.500 6.500h11v11h-11z",
  record: "M12 6a6 6 0 1 0 0 12 6 6 0 0 0 0-12z",
  frame: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM12 2v4M12 18v4M2 12h4M18 12h4",
  grid: "M4 4h16v16H4zM4 9.300h16M4 14.700h16M9.300 4v16M14.700 4v16",
  hand: "M8 12V6a1.500 1.500 0 0 1 3 0v5-7a1.500 1.500 0 0 1 3 0v7-5a1.500 1.500 0 0 1 3 0v7-3a1.500 1.500 0 0 1 3 0v6a6 6 0 0 1-6 6h-1c-2.500 0-4-1-5.500-3L4 14.500a1.500 1.500 0 0 1 2.500-1.700z",
  fog: "M7 9a4 4 0 0 1 7.800-1.200A3.500 3.500 0 1 1 17 14H7a2.500 2.500 0 0 1 0-5zM5 18h11M19 18h1M8 21h10",
  home: "M4 11l8-7 8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z",
  refresh: "M20 11a8 8 0 0 0-14.500-4.500L4 8M4 4v4h4M4 13a8 8 0 0 0 14.500 4.500L20 16M20 20v-4h-4",
  search: "M10.500 4a6.500 6.500 0 1 0 0 13 6.500 6.500 0 0 0 0-13zM20 20l-4.700-4.700",
  chevron: "M9 6l6 6-6 6",
  eye: "M2 12s3.500-6.500 10-6.500S22 12 22 12s-3.500 6.500-10 6.500S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
  eyeOff: "M3 3l18 18M10.600 5.600A10 10 0 0 1 12 5.500c6.500 0 10 6.500 10 6.500a17 17 0 0 1-3.200 3.900M6.500 7C3.600 9 2 12 2 12s3.500 6.500 10 6.500a10 10 0 0 0 4-.8M9.900 10a3 3 0 0 0 4.100 4.100",
  warning: "M12 4l9.500 16h-19zM12 10v4M12 17h.010",
  open: "M3 7a2 2 0 0 1 2-2h4l2 2.500h7a2 2 0 0 1 2 2V10M3 7v10a2 2 0 0 0 2 2h12.500L21 10H7l-3 9",
  spark: "M12 3l1.900 5.100L19 10l-5.100 1.900L12 17l-1.900-5.100L5 10l5.100-1.900zM19 16l.8 2.200L22 19l-2.200.8L19 22l-.8-2.200L16 19l2.200-.8z",
} as const;

export type IconName = keyof typeof PATHS;

const SVG = "http://www.w3.org/2000/svg";

export function icon(name: IconName, className = ""): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  const extra = name === "eyeOff" ? `${className} off` : className;
  svg.setAttribute("class", `icon ${extra}`.trim());
  svg.setAttribute("aria-hidden", "true");
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", PATHS[name]);
  svg.append(path);
  return svg;
}

/** The icon for a file, by its name. */
export function fileIcon(name: string, folder: boolean): IconName {
  if (folder) return "folder";
  if (/\.scene\.json$/i.test(name)) return "scene";
  if (/\.(glb|gltf)$/i.test(name)) return "cube";
  if (/\.(png|jpe?g|webp|gif|svg)$/i.test(name)) return "image";
  if (/\.(mp3|wav|ogg|m4a)$/i.test(name)) return "audio";
  if (/\.(mp4|webm|mov)$/i.test(name)) return "video";
  if (/\.(ts|tsx|js|mjs|cjs|json|html|css|rs|py|sh|toml|wgsl|glsl)$/i.test(name)) return "code";
  return "file";
}
