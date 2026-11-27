import { describe, expect, test } from "bun:test";
import { fileIconName, icon } from "./icons";

describe("icons", () => {
  test("icon creates an accessible decorative SVG element", () => {
    const svg = icon("search", 14);
    expect(svg.tagName.toLowerCase()).toBe("svg");
    expect(svg.getAttribute("width")).toBe("14");
    expect(svg.getAttribute("height")).toBe("14");
    expect(svg.getAttribute("aria-hidden")).toBe("true");
    expect(svg.children.length).toBeGreaterThan(0);
  });

  test("fileIconName picks an icon by file extension", () => {
    expect(fileIconName("main.rs")).toBe("fileCode");
    expect(fileIconName("app.tsx")).toBe("fileCode");
    expect(fileIconName("README.md")).toBe("fileDoc");
    expect(fileIconName("Cargo.toml")).toBe("fileConfig");
    expect(fileIconName("notes.bin")).toBe("file");
  });
});
