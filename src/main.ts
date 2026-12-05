import "./styles.css";
import { tauriApi } from "./api";
import { App, type AppElements } from "./app";

function byId<T extends HTMLElement>(id: string): T {
  const node = document.getElementById(id);
  if (!node) throw new Error(`#${id} not found`);
  return node as T;
}

window.addEventListener("DOMContentLoaded", () => {
  const elements: AppElements = {
    timeline: byId("timeline"),
    status: byId("status"),
    form: byId<HTMLFormElement>("command-form"),
    input: byId<HTMLInputElement>("command-input"),
    sendButton: byId<HTMLButtonElement>("send-button"),
    newGameButton: byId<HTMLButtonElement>("new-game-button"),
    retryButton: byId<HTMLButtonElement>("retry-button"),
  };
  const app = new App(tauriApi, elements);
  app.bind();
  void app.start();
});
