/** What a typed line asks for once the game is over. */
export type RestartIntent = "new" | "retry";

const RETRY_WORDS = ["再挑戦", "さいちょうせん", "リトライ", "retry", "もう一度", "もういちど", "同じマップ"];
const NEW_GAME_WORDS = [
  "新しいゲーム",
  "あたらしいげーむ",
  "ニューゲーム",
  "newgame",
  "restart",
  "リスタート",
  "次のループ",
  "つぎのループ",
];

function normalize(input: string): string {
  return input.replace(/\s+/g, "").toLowerCase();
}

/** Reads 「新しいゲーム」/「再挑戦」 (or NEW GAME / RETRY) typed into the chat. */
export function restartIntent(input: string): RestartIntent | null {
  const text = normalize(input);
  if (!text) return null;
  if (RETRY_WORDS.some((w) => text.includes(w))) return "retry";
  if (NEW_GAME_WORDS.some((w) => text.includes(w))) return "new";
  return null;
}
