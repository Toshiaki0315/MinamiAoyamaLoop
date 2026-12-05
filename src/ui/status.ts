import type { GameStatus, GameView } from "../types";
import { el } from "./dom";
import { renderMap } from "./map";

const LOW_TURNS = 3;

export function statusLabel(status: GameStatus): string {
  switch (status.type) {
    case "playing":
      return "探索中";
    case "escaped":
      return "脱出成功";
    case "dead":
      return "死亡";
    case "outOfTurns":
      return "ターン切れ";
  }
}

function heading(text: string, english: string): HTMLElement {
  const node = el("h2", "status__heading", text);
  node.dataset.en = english;
  return node;
}

function field(name: string, value: string, className = "status__value"): HTMLElement {
  const node = el("span", className, value);
  node.dataset.field = name;
  return node;
}

function row(label: string, value: HTMLElement): HTMLElement {
  const wrapper = el("div", "status__row");
  wrapper.append(el("span", "status__label", label), value);
  return wrapper;
}

function turnsSection(view: GameView): HTMLElement {
  const section = el("section", "status__section");
  const turns = field("turns", `${view.turnsLeft} / ${view.maxTurns}`, "status__turns");
  turns.classList.toggle("is-low", view.turnsLeft <= LOW_TURNS);
  const bar = el("div", "status__bar");
  const fill = el("div", "status__bar-fill");
  fill.dataset.field = "turn-bar";
  const ratio = view.maxTurns > 0 ? view.turnsLeft / view.maxTurns : 0;
  fill.style.width = `${Math.round(ratio * 100)}%`;
  bar.append(fill);
  section.append(heading("残りターン", "TURNS"), turns, bar);
  return section;
}

function mapSection(view: GameView): HTMLElement {
  const section = el("section", "status__section");
  section.append(heading("近傍マップ", "MAP"), renderMap(view.map));
  return section;
}

function inventorySection(view: GameView): HTMLElement {
  const section = el("section", "status__section");
  const list = el("ul", "status__inventory");
  list.dataset.field = "inventory";
  if (view.inventory.length === 0) list.textContent = "なし";
  for (const item of view.inventory) {
    const li = el("li", "status__item", item.name);
    li.title = item.description;
    list.append(li);
  }
  section.append(heading("所持品", "INVENTORY"), list);
  return section;
}

export function renderStatus(root: HTMLElement, view: GameView): void {
  root.classList.toggle("is-over", view.status.type !== "playing");
  const location = el("section", "status__section");
  location.append(
    heading("現在地", "LOCATION"),
    field("location", view.location, "status__location"),
    row("進める方角", field("exits", view.exits.length ? view.exits.join("・") : "なし")),
  );
  const meta = el("section", "status__section status__meta");
  meta.append(
    row("状態", field("status", statusLabel(view.status))),
    row("トーン", field("tone", view.tone)),
    row("AI", field("mode", view.llmEnabled ? "fm" : "簡易モード")),
    row("シード", field("seed", String(view.seed))),
  );
  root.replaceChildren(location, mapSection(view), turnsSection(view), inventorySection(view), meta);
}
