import type { GameView } from "../types";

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
    ...overrides,
  };
}
