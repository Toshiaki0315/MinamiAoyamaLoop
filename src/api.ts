import { invoke } from "@tauri-apps/api/core";
import type { GameApi, TurnResponse } from "./types";

/** Talks to the Rust backend through Tauri IPC. */
export const tauriApi: GameApi = {
  newGame: (seed?: number) => invoke<TurnResponse>("new_game", { seed: seed ?? null }),
  submit: (input: string) => invoke<TurnResponse>("submit_command", { input }),
};
