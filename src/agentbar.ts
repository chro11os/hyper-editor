// Minimal 1-line inline agent prompt bar (Ctrl/Cmd+K).
// Shows the active file/line context and dispatches the user's instruction to the agent PTY.

import { icon } from "./icons";

export interface AgentBarOptions {
  onSubmit: (prompt: string) => void;
  onClose: () => void;
}

export class AgentBar {
  readonly el: HTMLElement;
  isOpen = false;
  private ctx: HTMLElement;
  private input: HTMLInputElement;

  constructor(
    parent: HTMLElement,
    private opts: AgentBarOptions,
  ) {
    this.el = document.createElement("div");
    this.el.className = "agentbar";
    this.el.hidden = true;

    const badge = document.createElement("span");
    badge.className = "ab-badge";
    badge.append(icon("sparkle", 13));
    this.ctx = document.createElement("span");
    this.ctx.className = "ab-ctx";
    badge.append(this.ctx);

    this.input = document.createElement("input");
    this.input.type = "text";
    this.input.className = "ab-input";
    this.input.placeholder = "Ask agent to edit or explain…";
    this.input.setAttribute("aria-label", "Ask agent");
    this.input.spellcheck = false;

    const send = document.createElement("button");
    send.type = "button";
    send.className = "fb-btn fb-icon";
    send.title = "Send to agent";
    send.setAttribute("aria-label", "Send to agent");
    send.append(icon("send", 13));

    const close = document.createElement("button");
    close.type = "button";
    close.className = "fb-btn fb-icon fb-close";
    close.title = "Close agent bar";
    close.setAttribute("aria-label", "Close agent bar");
    close.append(icon("close", 13));

    this.el.append(badge, this.input, send, close);
    parent.append(this.el);

    this.input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        this.submit();
      } else if (e.key === "Escape") {
        e.preventDefault();
        this.hide(true);
      }
    });
    send.addEventListener("click", () => this.submit());
    close.addEventListener("click", () => this.hide(true));
  }

  show(contextLabel: string): void {
    this.ctx.textContent = contextLabel;
    this.el.hidden = false;
    this.isOpen = true;
    this.input.value = "";
    this.input.focus();
  }

  hide(notifyClose = false): void {
    if (!this.isOpen) return;
    this.isOpen = false;
    this.el.hidden = true;
    if (notifyClose) this.opts.onClose();
  }

  private submit(): void {
    const prompt = this.input.value.trim();
    if (!prompt) return;
    this.input.value = "";
    this.hide(false);
    this.opts.onSubmit(prompt);
  }
}
