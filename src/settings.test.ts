import { expect, test } from "bun:test";
import { applySettings } from "./settings";

test("applySettings sets the code font, size, tab width and theme", () => {
  const root = document.createElement("div");
  applySettings(root, {
    fontFamily: "Iosevka, monospace",
    fontSize: 15,
    tabWidth: 2,
    theme: "light",
  });
  expect(root.style.getPropertyValue("--code-font")).toBe("Iosevka, monospace");
  expect(root.style.getPropertyValue("--code-size")).toBe("15px");
  expect(root.style.getPropertyValue("--tab-size")).toBe("2");
  expect(root.dataset.theme).toBe("light");

  applySettings(root, {
    fontFamily: "x",
    fontSize: 13,
    tabWidth: 4,
    theme: "dark",
  });
  expect(root.dataset.theme).toBe("dark");
});
