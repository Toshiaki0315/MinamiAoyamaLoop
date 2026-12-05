import type { ChatMessage, MessageKind } from "../types";
import { el } from "./dom";

export const SPEAKER_LABELS: Record<MessageKind, string> = {
  gm: "GM",
  system: "SYSTEM",
  player: "YOU",
  solution: "模範解答",
};

export function createBubble(message: ChatMessage): HTMLElement {
  const bubble = el("div", `bubble bubble--${message.kind}`);
  bubble.append(
    el("span", "bubble__speaker", SPEAKER_LABELS[message.kind]),
    el("p", "bubble__text", message.text),
  );
  return bubble;
}

/** The scrolling message timeline. */
export class ChatTimeline {
  private typing: HTMLElement | null = null;

  constructor(private readonly root: HTMLElement) {}

  append(messages: ChatMessage[]): void {
    for (const message of messages) {
      this.root.insertBefore(createBubble(message), this.typing);
    }
    this.scrollToEnd();
  }

  /** Shows how the last player input was understood ("> GO NORTH"). */
  tagLastPlayer(echo: string): void {
    const players = this.root.querySelectorAll(".bubble--player");
    const last = players[players.length - 1];
    if (!last) return;
    last.querySelector(".bubble__echo")?.remove();
    last.append(el("span", "bubble__echo", `> ${echo}`));
  }

  showTyping(): void {
    if (this.typing) return;
    this.typing = el("div", "bubble bubble--gm typing");
    this.typing.setAttribute("aria-label", "GM が考えています");
    this.typing.append(el("span", "bubble__speaker", SPEAKER_LABELS.gm));
    const dots = el("p", "bubble__text typing__dots");
    dots.append(el("span"), el("span"), el("span"));
    this.typing.append(dots);
    this.root.append(this.typing);
    this.scrollToEnd();
  }

  hideTyping(): void {
    this.typing?.remove();
    this.typing = null;
  }

  clear(): void {
    this.root.replaceChildren();
    this.typing = null;
  }

  private scrollToEnd(): void {
    this.root.scrollTop = this.root.scrollHeight;
  }
}
