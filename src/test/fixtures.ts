import type { GameView, MapCell } from "../types";

const empty: MapCell = { kind: "empty", name: null, exits: [] };

/** Café in the middle, a visited gallery to the east, an unseen room north. */
export function sampleMap(): MapCell[] {
  return [
    empty,
    { kind: "unknown", name: null, exits: [] },
    empty,
    empty,
    { kind: "current", name: "純喫茶「ループ」", exits: ["north", "east"] },
    { kind: "visited", name: "画廊", exits: ["west"] },
    empty,
    empty,
    empty,
  ];
}

export function sampleView(overrides: Partial<GameView> = {}): GameView {
  return {
    seed: 42,
    tone: "ハードボイルド",
    location: "純喫茶「ループ」",
    exits: ["北", "東"],
    turnsLeft: 12,
    turnsTaken: 3,
    maxTurns: 15,
    inventory: [{ id: "memo", name: "番号のメモ", description: "4桁の数字。" }],
    status: { type: "playing" },
    llmEnabled: true,
    map: sampleMap(),
    ...overrides,
  };
}
