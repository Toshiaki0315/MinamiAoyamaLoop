import { describe, expect, it } from "vitest";
import { sampleMap } from "../test/fixtures";
import { renderMap } from "./map";

const cells = (root: HTMLElement) => Array.from(root.querySelectorAll<HTMLElement>(".map__cell"));

describe("renderMap", () => {
  it("draws a 3x3 grid in row order", () => {
    const root = renderMap(sampleMap());
    expect(root.dataset.field).toBe("map");
    expect(cells(root).map((c) => c.dataset.kind)).toEqual([
      "empty", "unknown", "empty",
      "empty", "current", "visited",
      "empty", "empty", "empty",
    ]);
  });

  it("names visited and current rooms, marks unseen rooms with ？", () => {
    const [, north, , , here, east, southWest] = cells(renderMap(sampleMap()));
    expect(here.textContent).toBe("純喫茶「ループ」");
    expect(here.getAttribute("aria-current")).toBe("location");
    expect(east.textContent).toBe("画廊");
    expect(north.textContent).toBe("？");
    expect(southWest.textContent).toBe("");
  });

  it("marks the exits each room has so connectors can be drawn", () => {
    const [, , , , here, east] = cells(renderMap(sampleMap()));
    expect(here.classList.contains("has-north")).toBe(true);
    expect(here.classList.contains("has-east")).toBe(true);
    expect(here.classList.contains("has-south")).toBe(false);
    expect(east.classList.contains("has-west")).toBe(true);
    const links = Array.from(here.querySelectorAll<HTMLElement>(".map__link")).map((l) => l.dataset.dir);
    expect(links).toEqual(["north", "east"]);
  });

  it("gives every room a readable tooltip", () => {
    const [, north, , , here] = cells(renderMap(sampleMap()));
    expect(here.title).toBe("現在地: 純喫茶「ループ」");
    expect(north.title).toBe("未踏の場所");
  });
});
