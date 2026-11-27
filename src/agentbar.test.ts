import { beforeEach, expect, test } from "bun:test";
import { AgentBar } from "./agentbar";

let parent: HTMLElement;
let submitted: string[];
let closed: number;
let bar: AgentBar;

beforeEach(() => {
  document.body.innerHTML = "";
  parent = document.createElement("div");
  document.body.append(parent);
  submitted = [];
  closed = 0;
  bar = new AgentBar(parent, {
    onSubmit: (prompt) => submitted.push(prompt),
    onClose: () => closed++,
  });
});

const input = () => parent.querySelector(".ab-input") as HTMLInputElement;

test("hidden until shown; displays context label and focuses input", () => {
  expect(bar.isOpen).toBe(false);
  bar.show("src/main.ts:10-20");
  expect(bar.isOpen).toBe(true);
  expect(parent.querySelector(".ab-ctx")?.textContent).toBe(
    "src/main.ts:10-20",
  );
  expect(document.activeElement).toBe(input());
});

test("Enter submits non-empty prompt and closes; Escape cancels", () => {
  bar.show("main.rs:5");
  input().value = "add error handling";
  input().dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
  );
  expect(submitted).toEqual(["add error handling"]);
  expect(bar.isOpen).toBe(false);

  bar.show("main.rs:5");
  input().dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
  );
  expect(bar.isOpen).toBe(false);
  expect(closed).toBe(1);
});
