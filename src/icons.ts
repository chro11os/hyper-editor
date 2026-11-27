// Minimal 16x16 monochrome SVG line icons, drawn with currentColor.
// Static markup only, no user input.

const PATHS = {
  newFile: '<path d="M4 1.5h5l3 3v10H4z"/><path d="M8 7v5M5.5 9.5h5"/>',
  newFolder:
    '<path d="M1.5 3.5h5l1.5 1.5h6.5v8h-13z"/><path d="M8 7v4.5M5.75 9.25h4.5"/>',
  openFolder:
    '<path d="M1.5 3.5h5l1.5 1.5h6.5v2"/><path d="M1.5 3.5v9h11l2-5.5h-11l-2 5.5"/>',
  newProject:
    '<rect x="2" y="2" width="12" height="12"/><path d="M8 5v6M5 8h6"/>',
  folder: '<path d="M1.5 3.5h5l1.5 1.5h6.5v8h-13z"/>',
  file: '<path d="M3.5 1.5h6l3 3v10h-9z"/><path d="M9.5 1.5v3h3"/>',
  fileCode:
    '<path d="M3.5 1.5h6l3 3v10h-9z"/><path d="M6.5 8.5L5 10l1.5 1.5M9.5 8.5L11 10l-1.5 1.5"/>',
  fileDoc:
    '<path d="M3.5 1.5h6l3 3v10h-9z"/><path d="M5.5 7.5h5M5.5 10h5M5.5 12.5h3"/>',
  fileConfig:
    '<path d="M3.5 1.5h6l3 3v10h-9z"/><path d="M6.5 8a1.5 1.5 0 0 0 0 3M9.5 8a1.5 1.5 0 0 1 0 3"/>',
  chevronRight: '<path d="M6 4l4 4-4 4"/>',
  chevronDown: '<path d="M4 6l4 4 4-4"/>',
  close: '<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>',
  plus: '<path d="M8 3.5v9M3.5 8h9"/>',
  search: '<circle cx="7" cy="7" r="4.5"/><path d="M10.5 10.5L14 14"/>',
  arrowUp: '<path d="M8 12.5v-9M4.5 7L8 3.5 11.5 7"/>',
  arrowDown: '<path d="M8 3.5v9M4.5 9L8 12.5 11.5 9"/>',
  arrowRight: '<path d="M3.5 8h9M9 4.5L12.5 8 9 11.5"/>',
  refresh:
    '<path d="M12.5 8a4.5 4.5 0 1 1-1.3-3.2L13 6.5"/><path d="M13 3.5v3h-3"/>',
  collapseAll: '<path d="M4.5 4.5L8 7.5l3.5-3M4.5 11.5L8 8.5l3.5 3"/>',
  terminal:
    '<rect x="1.5" y="2.5" width="13" height="11"/><path d="M4.5 6.5L7 8.5 4.5 10.5M8.5 10.5h3"/>',
  sparkle:
    '<path d="M8 2l1.4 4.1L13.5 7.5 9.4 8.9 8 13l-1.4-4.1-4.1-1.4 4.1-1.4z"/>',
  send: '<path d="M2.5 8l11-4.5-4.5 11-1.8-4.7z"/>',
  filter: '<path d="M2.5 3.5h11l-4 4.5v4.5l-3-1.5V8z"/>',
} as const;

export type IconName = keyof typeof PATHS;

const CODE_EXTS = new Set([
  "rs",
  "ts",
  "tsx",
  "mts",
  "cts",
  "js",
  "jsx",
  "mjs",
  "cjs",
  "py",
  "pyi",
  "css",
  "html",
  "sh",
  "c",
  "h",
  "cpp",
  "go",
]);
const DOC_EXTS = new Set(["md", "markdown", "txt", "rst"]);
const CONFIG_EXTS = new Set(["json", "toml", "yaml", "yml", "ini", "lock"]);

/** Picks a monochrome file icon based on extension. */
export function fileIconName(name: string): IconName {
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return "file";
  const ext = name.slice(dot + 1).toLowerCase();
  if (CODE_EXTS.has(ext)) return "fileCode";
  if (DOC_EXTS.has(ext)) return "fileDoc";
  if (CONFIG_EXTS.has(ext)) return "fileConfig";
  return "file";
}

/** Creates an inline decorative SVG icon element. */
export function icon(name: IconName, size = 14): SVGSVGElement {
  const wrap = document.createElement("span");
  wrap.innerHTML = `<svg class="icon" viewBox="0 0 16 16" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${PATHS[name]}</svg>`;
  return wrap.firstElementChild as SVGSVGElement;
}
