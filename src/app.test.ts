import { beforeEach, describe, expect, it, vi } from "vitest";
import { App, type AppElements } from "./app";
import type { GameApi, TurnResponse } from "./types";
import { sampleView } from "./test/fixtures";

function response(text: string, overrides = {}): TurnResponse {
  return { messages: [{ kind: "gm", text }], state: sampleView(overrides) };
}

function setupDom(): AppElements {
  document.body.innerHTML = `
    <div id="timeline"></div>
    <aside id="status"></aside>
    <form id="form"><input id="input" /><button id="send" type="submit">送信</button></form>
    <button id="new-game" type="button">New</button>
    <button id="retry" type="button">Retry</button>`;
  const q = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
  return {
    timeline: q("timeline"),
    status: q("status"),
    form: q<HTMLFormElement>("form"),
    input: q<HTMLInputElement>("input"),
    sendButton: q<HTMLButtonElement>("send"),
    newGameButton: q<HTMLButtonElement>("new-game"),
    retryButton: q<HTMLButtonElement>("retry"),
  };
}

const bubbleTexts = (els: AppElements) =>
  [...els.timeline.querySelectorAll(".bubble:not(.typing) .bubble__text")].map((e) => e.textContent);

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("App", () => {
  let els: AppElements;
  let api: { newGame: ReturnType<typeof vi.fn>; submit: ReturnType<typeof vi.fn> };
  let app: App;

  beforeEach(() => {
    els = setupDom();
    api = {
      newGame: vi.fn().mockResolvedValue(response("夜が始まる。")),
      submit: vi.fn().mockResolvedValue(response("北に進んだ。", { turnsLeft: 11 })),
    };
    app = new App(api as unknown as GameApi, els);
    app.bind();
  });

  it("start renders intro and status", async () => {
    await app.start(7);
    expect(api.newGame).toHaveBeenCalledWith(7);
    expect(bubbleTexts(els)).toEqual(["夜が始まる。"]);
    expect(els.status.querySelector("[data-field=location]")?.textContent).toBe("純喫茶「ループ」");
  });

  it("start clears the previous timeline", async () => {
    await app.start();
    await app.send("北へ");
    await app.start();
    expect(bubbleTexts(els)).toEqual(["夜が始まる。"]);
  });

  it("send shows the player bubble, then the response", async () => {
    await app.start();
    await app.send("北へ");
    expect(api.submit).toHaveBeenCalledWith("北へ");
    expect(bubbleTexts(els)).toEqual(["夜が始まる。", "北へ", "北に進んだ。"]);
    expect(els.timeline.querySelectorAll(".bubble--player").length).toBe(1);
    expect(els.status.querySelector("[data-field=turns]")?.textContent).toBe("11 / 15");
  });

  it("tags the player bubble with the English echo of the command", async () => {
    api.submit.mockResolvedValueOnce({ ...response("北に進んだ。"), echo: "GO NORTH" });
    await app.send("北へ行く");
    expect(els.timeline.querySelector(".bubble--player .bubble__echo")?.textContent).toBe("> GO NORTH");
  });

  it("ignores blank input", async () => {
    await app.send("   ");
    expect(api.submit).not.toHaveBeenCalled();
  });

  it("disables input and shows typing indicator while waiting", async () => {
    const pending = deferred<TurnResponse>();
    api.submit.mockReturnValueOnce(pending.promise);
    const sending = app.send("机を調べる");
    expect(app.busy).toBe(true);
    expect(els.input.disabled).toBe(true);
    expect(els.sendButton.disabled).toBe(true);
    expect(els.timeline.querySelector(".typing")).not.toBeNull();
    await app.send("二重送信");
    expect(api.submit).toHaveBeenCalledTimes(1);
    pending.resolve(response("机を開けた。"));
    await sending;
    expect(app.busy).toBe(false);
    expect(els.input.disabled).toBe(false);
    expect(els.timeline.querySelector(".typing")).toBeNull();
  });

  it("reports backend errors as system messages", async () => {
    api.submit.mockRejectedValueOnce("ゲームが開始されていません");
    await app.send("北");
    const system = els.timeline.querySelector(".bubble--system .bubble__text")?.textContent;
    expect(system).toContain("ゲームが開始されていません");
    expect(app.busy).toBe(false);
  });

  it("form submit sends and clears the input", async () => {
    els.input.value = "東へ";
    els.form.dispatchEvent(new Event("submit", { cancelable: true }));
    await vi.waitFor(() => expect(api.submit).toHaveBeenCalledWith("東へ"));
    expect(els.input.value).toBe("");
  });

  it("arrow keys browse history", async () => {
    await app.send("北へ");
    await app.send("机を調べる");
    const key = (k: string) => els.input.dispatchEvent(new KeyboardEvent("keydown", { key: k }));
    key("ArrowUp");
    expect(els.input.value).toBe("机を調べる");
    key("ArrowUp");
    expect(els.input.value).toBe("北へ");
    key("ArrowDown");
    expect(els.input.value).toBe("机を調べる");
    key("ArrowDown");
    expect(els.input.value).toBe("");
  });

  it("new game button starts a new run", async () => {
    els.newGameButton.click();
    await vi.waitFor(() => expect(api.newGame).toHaveBeenCalledTimes(1));
  });

  it("changes the placeholder when the game is over", async () => {
    api.submit.mockResolvedValueOnce(response("脱出した。", { status: { type: "escaped" } }));
    await app.send("鍵を使う");
    expect(els.input.placeholder).toContain("新しいゲーム");
  });

  it("offers a retry on the same map only after a failed run", async () => {
    await app.start();
    expect(els.retryButton.hidden).toBe(true);

    api.submit.mockResolvedValueOnce(response("時間切れ。", { status: { type: "outOfTurns" }, seed: 123 }));
    await app.send("北");
    expect(els.retryButton.hidden).toBe(false);
    expect(els.input.placeholder).toContain("同じマップで再挑戦");

    els.retryButton.click();
    await vi.waitFor(() => expect(api.newGame).toHaveBeenLastCalledWith(123));
    await vi.waitFor(() => expect(els.retryButton.hidden).toBe(true));
  });

  it("offers a retry after dying, but not after escaping", async () => {
    api.submit.mockResolvedValueOnce(response("床が抜けた。", { status: { type: "dead", cause: "x" } }));
    await app.send("床を調べる");
    expect(els.retryButton.hidden).toBe(false);

    api.submit.mockResolvedValueOnce(response("脱出した。", { status: { type: "escaped" } }));
    await app.send("鍵を使う");
    expect(els.retryButton.hidden).toBe(true);
  });

  it("disables the retry button while waiting", async () => {
    const pending = deferred<TurnResponse>();
    api.submit.mockReturnValueOnce(pending.promise);
    const sending = app.send("北");
    expect(els.retryButton.disabled).toBe(true);
    pending.resolve(response("北に進んだ。"));
    await sending;
    expect(els.retryButton.disabled).toBe(false);
  });

  it("starts the next loop when 新しいゲーム is typed after the game ends", async () => {
    api.submit.mockResolvedValueOnce(response("脱出した。", { status: { type: "escaped" } }));
    await app.send("鍵を使う");
    api.newGame.mockClear();
    api.submit.mockClear();

    await app.send("新しいゲーム");
    expect(api.submit).not.toHaveBeenCalled();
    expect(api.newGame).toHaveBeenCalledWith(undefined);
    expect(bubbleTexts(els)).toEqual(["夜が始まる。"]);
  });

  it("replays the same map when 再挑戦 is typed after a failed run", async () => {
    api.submit.mockResolvedValueOnce(response("時間切れ。", { status: { type: "outOfTurns" }, seed: 77 }));
    await app.send("北");
    api.submit.mockClear();

    await app.send("再挑戦");
    expect(api.submit).not.toHaveBeenCalled();
    expect(api.newGame).toHaveBeenLastCalledWith(77);
  });

  it("treats 新しいゲーム as a normal command while still playing", async () => {
    await app.start();
    api.newGame.mockClear();
    await app.send("新しいゲーム");
    expect(api.newGame).not.toHaveBeenCalled();
    expect(api.submit).toHaveBeenCalledWith("新しいゲーム");
  });
});
