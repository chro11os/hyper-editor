// Applies settings.json (read by Rust) to the page as CSS custom properties.

export interface Settings {
  fontFamily: string;
  fontSize: number;
  tabWidth: number;
  theme: "dark" | "light";
}

export function applySettings(root: HTMLElement, s: Settings): void {
  root.style.setProperty("--code-font", s.fontFamily);
  root.style.setProperty("--code-size", `${s.fontSize}px`);
  root.style.setProperty("--tab-size", String(s.tabWidth));
  root.dataset.theme = s.theme;
}
