import type { MapCell } from "../types";
import { el } from "./dom";

function cellTitle(cell: MapCell): string {
  switch (cell.kind) {
    case "current":
      return `現在地: ${cell.name ?? ""}`;
    case "visited":
      return cell.name ?? "";
    case "unknown":
      return "未踏の場所";
    case "empty":
      return "";
  }
}

function cellText(cell: MapCell): string {
  if (cell.kind === "unknown") return "？";
  return cell.name ?? "";
}

function renderCell(cell: MapCell): HTMLElement {
  const node = el("div", "map__cell", cellText(cell));
  node.dataset.kind = cell.kind;
  for (const exit of cell.exits) {
    node.classList.add(`has-${exit}`);
    const link = el("span", `map__link map__link--${exit}`);
    link.dataset.dir = exit;
    link.setAttribute("aria-hidden", "true");
    node.append(link);
  }
  const title = cellTitle(cell);
  if (title) node.title = title;
  if (cell.kind === "current") node.setAttribute("aria-current", "location");
  return node;
}

/** The nearby map: a 3×3 grid centred on the player. */
export function renderMap(cells: MapCell[]): HTMLElement {
  const grid = el("div", "map");
  grid.dataset.field = "map";
  grid.setAttribute("role", "img");
  grid.setAttribute("aria-label", "近傍マップ");
  grid.append(...cells.map(renderCell));
  return grid;
}
