// Find / replace bar. Holds only the query text; matching happens in Rust.

import type { Action, ViewState } from "./protocol";

export interface FindTarget {
  dispatch(action: Action): Promise<void>;
  focus(): void;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className: string,
  parent: HTMLElement,
  text?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  e.className = className;
  if (text !== undefined) e.textContent = text;
  parent.append(e);
  return e;
}

export class FindBar {
  readonly el: HTMLElement;
  isOpen = false;
  private caseSensitive = false;
  private find: HTMLInputElement;
  private replace: HTMLInputElement;
  private replaceRow: HTMLElement;
  private caseBtn: HTMLButtonElement;
  private count: HTMLElement;

  constructor(
    parent: HTMLElement,
    private target: FindTarget,
  ) {
    this.el = el("div", "findbar", parent);
    this.el.hidden = true;

    const findRow = el("div", "fb-row", this.el);
    this.find = el("input", "fb-find", findRow);
    this.find.placeholder = "Find";
    this.find.setAttribute("aria-label", "Find");
    this.find.spellcheck = false;
    this.caseBtn = el("button", "fb-btn fb-case", findRow, "Aa");
    this.caseBtn.title = "Match case";
    this.caseBtn.setAttribute("aria-pressed", "false");
    const prev = el("button", "fb-btn", findRow, "Prev");
    const next = el("button", "fb-btn", findRow, "Next");
    this.count = el("span", "fb-count", findRow);
    const close = el("button", "fb-btn fb-close", findRow, "×");
    close.setAttribute("aria-label", "Close find");

    this.replaceRow = el("div", "fb-row fb-replace-row", this.el);
    this.replace = el("input", "fb-replace", this.replaceRow);
    this.replace.placeholder = "Replace";
    this.replace.setAttribute("aria-label", "Replace");
    this.replace.spellcheck = false;
    const one = el("button", "fb-btn fb-one", this.replaceRow, "Replace");
    const all = el("button", "fb-btn fb-all", this.replaceRow, "All");

    for (const b of this.el.querySelectorAll("button")) b.type = "button";

    this.find.addEventListener("input", () => this.sendQuery());
    this.find.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        this.step(e.shiftKey);
      }
    });
    this.replace.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        this.replaceOne();
      }
    });
    this.el.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        this.hide();
      }
    });
    this.caseBtn.addEventListener("click", () => {
      this.caseSensitive = !this.caseSensitive;
      this.caseBtn.setAttribute("aria-pressed", String(this.caseSensitive));
      this.sendQuery();
    });
    prev.addEventListener("click", () => this.step(true));
    next.addEventListener("click", () => this.step(false));
    close.addEventListener("click", () => this.hide());
    one.addEventListener("click", () => this.replaceOne());
    all.addEventListener("click", () => {
      void this.target.dispatch({
        type: "replaceAll",
        replacement: this.replace.value,
      });
    });
  }

  /** Opens the bar (with the replace row if asked) and focuses the query. */
  show(replace: boolean): void {
    this.el.hidden = false;
    this.replaceRow.hidden = !replace;
    this.isOpen = true;
    this.find.focus();
    this.find.select();
    if (this.find.value) this.sendQuery();
  }

  hide(): void {
    if (!this.isOpen) return;
    this.isOpen = false;
    this.el.hidden = true;
    void this.target.dispatch({ type: "closeFind" });
    this.target.focus();
  }

  /** Shows "n of m" from the latest state. */
  update(state: ViewState): void {
    const f = state.find;
    this.count.textContent = !f
      ? ""
      : f.count === 0
        ? "No results"
        : f.current === null
          ? `${f.count} matches`
          : `${f.current + 1} of ${f.count}`;
  }

  private sendQuery(): void {
    void this.target.dispatch({
      type: "setFind",
      query: this.find.value,
      caseSensitive: this.caseSensitive,
    });
  }

  private step(backwards: boolean): void {
    void this.target.dispatch({ type: "findNext", backwards });
  }

  private replaceOne(): void {
    void this.target.dispatch({
      type: "replace",
      replacement: this.replace.value,
    });
  }
}
