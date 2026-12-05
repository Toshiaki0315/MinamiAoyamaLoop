import { describe, expect, it } from "vitest";
import { sampleView } from "../test/fixtures";
import { renderStatus, statusLabel } from "./status";

const text = (root: HTMLElement, sel: string) => root.querySelector(sel)?.textContent ?? "";

describe("statusLabel", () => {
  it("labels every status", () => {
    expect(statusLabel({ type: "playing" })).toBe("探索中");
    expect(statusLabel({ type: "escaped" })).toBe("脱出成功");
    expect(statusLabel({ type: "dead", cause: "x" })).toBe("死亡");
    expect(statusLabel({ type: "outOfTurns" })).toBe("ターン切れ");
  });
});

describe("renderStatus", () => {
  it("shows location, turns, exits, tone and mode", () => {
    const root = document.createElement("div");
    renderStatus(root, sampleView());
    expect(text(root, "[data-field=location]")).toBe("純喫茶「ループ」");
    expect(text(root, "[data-field=turns]")).toBe("12 / 15");
    expect(text(root, "[data-field=exits]")).toBe("北・東");
    expect(text(root, "[data-field=tone]")).toBe("ハードボイルド");
    expect(text(root, "[data-field=mode]")).toBe("fm");
    expect(text(root, "[data-field=status]")).toBe("探索中");
    expect(text(root, "[data-field=seed]")).toBe("42");
    const bar = root.querySelector<HTMLElement>("[data-field=turn-bar]")!;
    expect(bar.style.width).toBe("80%");
  });

  it("labels exits as movable directions, not as the goal", () => {
    const root = document.createElement("div");
    renderStatus(root, sampleView());
    const label = root.querySelector("[data-field=exits]")?.previousElementSibling;
    expect(label?.textContent).toBe("進める方角");
    expect(root.textContent).not.toContain("出口");
  });

  it("shows the nearby map right after the location", () => {
    const root = document.createElement("div");
    renderStatus(root, sampleView());
    const sections = Array.from(root.querySelectorAll(".status__section"));
    expect(sections[1].querySelector(".status__heading")?.textContent).toBe("近傍マップ");
    expect(sections[1].querySelectorAll("[data-field=map] .map__cell").length).toBe(9);
  });

  it("pairs each heading with an English caption like an 80s status screen", () => {
    const root = document.createElement("div");
    renderStatus(root, sampleView());
    const captions = [...root.querySelectorAll<HTMLElement>(".status__heading")].map((h) => h.dataset.en);
    expect(captions).toEqual(["LOCATION", "MAP", "TURNS", "INVENTORY"]);
  });

  it("lists inventory with descriptions as tooltips", () => {
    const root = document.createElement("div");
    renderStatus(root, sampleView());
    const items = root.querySelectorAll("[data-field=inventory] li");
    expect(items.length).toBe(1);
    expect(items[0].textContent).toBe("番号のメモ");
    expect(items[0].getAttribute("title")).toBe("4桁の数字。");
  });

  it("shows placeholders for empty inventory and no exits, offline mode", () => {
    const root = document.createElement("div");
    renderStatus(root, sampleView({ inventory: [], exits: [], llmEnabled: false }));
    expect(text(root, "[data-field=inventory]")).toBe("なし");
    expect(text(root, "[data-field=exits]")).toBe("なし");
    expect(text(root, "[data-field=mode]")).toBe("簡易モード");
  });

  it("flags low turns and game over", () => {
    const root = document.createElement("div");
    renderStatus(root, sampleView({ turnsLeft: 3 }));
    expect(root.querySelector("[data-field=turns]")?.classList.contains("is-low")).toBe(true);
    renderStatus(root, sampleView({ status: { type: "escaped" } }));
    expect(root.classList.contains("is-over")).toBe(true);
    expect(root.querySelectorAll("[data-field=location]").length).toBe(1);
  });
});
