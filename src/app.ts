import { CommandHistory } from "./history";
import type { ChatMessage, GameApi, GameView, TurnResponse } from "./types";
import { ChatTimeline } from "./ui/chat";
import { renderStatus } from "./ui/status";

export interface AppElements {
  timeline: HTMLElement;
  status: HTMLElement;
  form: HTMLFormElement;
  input: HTMLInputElement;
  sendButton: HTMLButtonElement;
  newGameButton: HTMLButtonElement;
}

const PLACEHOLDER_PLAYING = "例: つくえを しらべる / 北へ行く / かぎを とびらに つかう";
const PLACEHOLDER_OVER = "ゲーム終了。「新しいゲーム」で再挑戦できます";

/** Wires the chat UI to the game backend. */
export class App {
  private readonly timeline: ChatTimeline;
  private readonly history = new CommandHistory();
  private pending = false;

  constructor(
    private readonly api: GameApi,
    private readonly el: AppElements,
  ) {
    this.timeline = new ChatTimeline(el.timeline);
  }

  bind(): void {
    this.el.form.addEventListener("submit", (event) => {
      event.preventDefault();
      const text = this.el.input.value;
      this.el.input.value = "";
      void this.send(text);
    });
    this.el.input.addEventListener("keydown", (event) => this.onKeyDown(event));
    this.el.newGameButton.addEventListener("click", () => void this.start());
  }

  async start(seed?: number): Promise<void> {
    this.timeline.clear();
    await this.request(() => this.api.newGame(seed));
  }

  async send(text: string): Promise<void> {
    const input = text.trim();
    if (!input || this.pending) return;
    this.history.push(input);
    this.timeline.append([{ kind: "player", text: input }]);
    await this.request(() => this.api.submit(input));
  }

  get busy(): boolean {
    return this.pending;
  }

  private async request(call: () => Promise<TurnResponse>): Promise<void> {
    this.setBusy(true);
    try {
      const response = await call();
      this.timeline.hideTyping();
      this.timeline.append(response.messages);
      this.updateState(response.state);
    } catch (error) {
      this.timeline.hideTyping();
      this.timeline.append([errorMessage(error)]);
    } finally {
      this.setBusy(false);
    }
  }

  private updateState(view: GameView): void {
    renderStatus(this.el.status, view);
    const over = view.status.type !== "playing";
    this.el.input.placeholder = over ? PLACEHOLDER_OVER : PLACEHOLDER_PLAYING;
  }

  private setBusy(busy: boolean): void {
    this.pending = busy;
    this.el.input.disabled = busy;
    this.el.sendButton.disabled = busy;
    this.el.newGameButton.disabled = busy;
    if (busy) {
      this.timeline.showTyping();
      return;
    }
    this.el.input.focus();
  }

  private onKeyDown(event: KeyboardEvent): void {
    if (event.isComposing) return;
    const value =
      event.key === "ArrowUp"
        ? this.history.previous(this.el.input.value)
        : event.key === "ArrowDown"
          ? this.history.next()
          : undefined;
    if (value === undefined) return;
    event.preventDefault();
    this.el.input.value = value;
  }
}

function errorMessage(error: unknown): ChatMessage {
  const detail = error instanceof Error ? error.message : String(error);
  return { kind: "system", text: `エラー: ${detail}` };
}
