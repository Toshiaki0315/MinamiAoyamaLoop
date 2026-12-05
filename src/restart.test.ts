import { describe, expect, it } from "vitest";
import { restartIntent } from "./restart";

describe("restartIntent", () => {
  it("reads typed requests for the next loop", () => {
    for (const input of ["新しいゲーム", "新しいゲームへ", "新しいゲームを始める", "次のループへ", "ニューゲーム", "NEW GAME", "restart", "リスタート"]) {
      expect(restartIntent(input), input).toBe("new");
    }
  });

  it("reads typed requests to replay the same map", () => {
    for (const input of ["再挑戦", "同じマップで再挑戦", "もう一度", "リトライ", "RETRY"]) {
      expect(restartIntent(input), input).toBe("retry");
    }
  });

  it("ignores ordinary commands", () => {
    for (const input of ["北へ行く", "LOOK", "ゲームを調べる", ""]) {
      expect(restartIntent(input), input).toBeNull();
    }
  });
});
