import { CommandHistory } from "./history";
import { restartIntent } from "./restart";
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
  /** Restarts the same seed; shown only after a failed run. */
  retryButton: HTMLButtonElement;
}

const PLACEHOLDER_PLAYING = "例: つくえを しらべる / 北へ行く / かぎを とびらに つかう / LOOK";
const PLACEHOLDER_ESCAPED = "ゲーム終了。「新しいゲーム」と入力して次のループへ";
const PLACEHOLDER_FAILED = "ゲーム終了。「再挑戦」で同じマップで再挑戦、「新しいゲーム」で次のループへ";

/** Wires the chat UI to the game backend. */
export class App {
  private readonly timeline: ChatTimeline;
  private readonly history = new CommandHistory();
  private pending = false;
  private seed: number | undefined;
  private over = false;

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
    this.el.retryButton.addEventListener("click", () => void this.start(this.seed));
  }

  async start(seed?: number): Promise<void> {
    this.timeline.clear();
    await this.request(() => this.api.newGame(seed));
  }

  async send(text: string): Promise<void> {
    const input = text.trim();
    if (!input || this.pending) return;
    this.history.push(input);
    const restart = this.over ? restartIntent(input) : null;
    if (restart) {
      await this.start(restart === "retry" ? this.seed : undefined);
      return;
    }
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
      if (response.echo) this.timeline.tagLastPlayer(response.echo);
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
    this.seed = view.seed;
    this.over = view.status.type !== "playing";
    const failed = view.status.type === "dead" || view.status.type === "outOfTurns";
    this.el.retryButton.hidden = !failed;
    this.el.input.placeholder = placeholder(view);
  }

  private setBusy(busy: boolean): void {
    this.pending = busy;
    this.el.input.disabled = busy;
    this.el.sendButton.disabled = busy;
    this.el.newGameButton.disabled = busy;
    this.el.retryButton.disabled = busy;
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

function placeholder(view: GameView): string {
  switch (view.status.type) {
    case "playing":
      return PLACEHOLDER_PLAYING;
    case "escaped":
      return PLACEHOLDER_ESCAPED;
    default:
      return PLACEHOLDER_FAILED;
  }
}

function errorMessage(error: unknown): ChatMessage {
  const detail = error instanceof Error ? error.message : String(error);
  return { kind: "system", text: `エラー: ${detail}` };
}
