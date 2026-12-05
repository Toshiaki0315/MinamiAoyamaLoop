import { beforeEach, describe, expect, it } from "vitest";
import { ChatTimeline, createBubble } from "./chat";

describe("createBubble", () => {
  it("marks the speaker kind and shows the label", () => {
    const el = createBubble({ kind: "gm", text: "霧が出てきた。" });
    expect(el.classList.contains("bubble")).toBe(true);
    expect(el.classList.contains("bubble--gm")).toBe(true);
    expect(el.querySelector(".bubble__speaker")?.textContent).toBe("GM");
    expect(el.querySelector(".bubble__text")?.textContent).toBe("霧が出てきた。");
  });

  it("renders text safely (no HTML injection)", () => {
    const el = createBubble({ kind: "player", text: "<img src=x onerror=alert(1)>" });
    expect(el.querySelector("img")).toBeNull();
    expect(el.querySelector(".bubble__text")?.textContent).toContain("<img");
  });

  it("renders the model answer as its own bubble", () => {
    const el = createBubble({ kind: "solution", text: "最短 2 ターン\n1. 机を調べる\n2. 鍵を取る" });
    expect(el.classList.contains("bubble--solution")).toBe(true);
    expect(el.querySelector(".bubble__speaker")?.textContent).toBe("模範解答");
    expect(el.querySelector(".bubble__text")?.textContent).toContain("1. 机を調べる");
  });

  it("uses distinct classes for each kind", () => {
    expect(createBubble({ kind: "system", text: "x" }).className).toContain("bubble--system");
    expect(createBubble({ kind: "player", text: "x" }).className).toContain("bubble--player");
  });
});

describe("ChatTimeline", () => {
  let root: HTMLElement;
  let timeline: ChatTimeline;

  beforeEach(() => {
    root = document.createElement("div");
    timeline = new ChatTimeline(root);
  });

  it("appends bubbles in order", () => {
    timeline.append([
      { kind: "player", text: "北へ" },
      { kind: "gm", text: "北に進んだ。" },
    ]);
    const texts = [...root.querySelectorAll(".bubble__text")].map((e) => e.textContent);
    expect(texts).toEqual(["北へ", "北に進んだ。"]);
  });

  it("shows a single typing indicator that stays last", () => {
    timeline.showTyping();
    timeline.showTyping();
    expect(root.querySelectorAll(".typing").length).toBe(1);
    timeline.append([{ kind: "player", text: "x" }]);
    expect(root.lastElementChild?.classList.contains("typing")).toBe(true);
    timeline.hideTyping();
    expect(root.querySelector(".typing")).toBeNull();
  });

  it("tags the latest player bubble with the parsed command", () => {
    timeline.append([
      { kind: "player", text: "北へ" },
      { kind: "gm", text: "北に進んだ。" },
      { kind: "player", text: "かぎを とる" },
    ]);
    timeline.tagLastPlayer("TAKE 真鍮の鍵");
    const tags = [...root.querySelectorAll(".bubble__echo")].map((e) => e.textContent);
    expect(tags).toEqual(["> TAKE 真鍮の鍵"]);
    expect(root.querySelectorAll(".bubble--player")[1].querySelector(".bubble__echo")).not.toBeNull();
  });

  it("ignores a tag when there is no player bubble", () => {
    timeline.append([{ kind: "gm", text: "a" }]);
    timeline.tagLastPlayer("LOOK");
    expect(root.querySelector(".bubble__echo")).toBeNull();
  });

  it("clears all messages", () => {
    timeline.append([{ kind: "gm", text: "a" }]);
    timeline.clear();
    expect(root.children.length).toBe(0);
  });
});
