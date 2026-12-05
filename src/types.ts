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

export type Direction = "north" | "east" | "south" | "west";

export interface MapCell {
  kind: "empty" | "unknown" | "visited" | "current";
  name: string | null;
  exits: Direction[];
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
  /** 3×3 nearby map, row by row from the north-west. */
  map: MapCell[];
}

export interface TurnResponse {
  messages: ChatMessage[];
  state: GameView;
  /** The interpreted command in English ("GO NORTH"), for player turns. */
  echo?: string | null;
}

export interface GameApi {
  newGame(seed?: number): Promise<TurnResponse>;
  submit(input: string): Promise<TurnResponse>;
}
