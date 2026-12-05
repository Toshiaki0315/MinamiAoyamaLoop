// Mirrors the serialised Rust types in src-tauri/src/session/mod.rs.

export type MessageKind = "gm" | "system" | "player" | "solution";

export interface ChatMessage {
  kind: MessageKind;
  text: string;
}

export type GameStatus =
  | { type: "playing" }
  | { type: "escaped" }
  | { type: "dead"; cause: string }
  | { type: "outOfTurns" };

export interface ItemView {
  id: string;
  name: string;
  description: string;
}

export interface GameView {
  seed: number;
  tone: string;
  location: string;
  exits: string[];
  turnsLeft: number;
  turnsTaken: number;
  maxTurns: number;
  inventory: ItemView[];
  status: GameStatus;
  llmEnabled: boolean;
}

export interface TurnResponse {
  messages: ChatMessage[];
  state: GameView;
}

export interface GameApi {
  newGame(seed?: number): Promise<TurnResponse>;
  submit(input: string): Promise<TurnResponse>;
}
