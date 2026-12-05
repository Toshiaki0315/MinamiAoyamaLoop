import { describe, expect, it } from "vitest";
import { CommandHistory } from "./history";

describe("CommandHistory", () => {
  it("walks back through entries, newest first", () => {
    const h = new CommandHistory();
    h.push("北へ行く");
    h.push("机を調べる");
    expect(h.previous("")).toBe("机を調べる");
    expect(h.previous("")).toBe("北へ行く");
    expect(h.previous("")).toBe("北へ行く");
  });

  it("returns the draft after walking forward past the newest entry", () => {
    const h = new CommandHistory();
    h.push("a");
    h.push("b");
    expect(h.previous("書きかけ")).toBe("b");
    expect(h.previous("ignored")).toBe("a");
    expect(h.next()).toBe("b");
    expect(h.next()).toBe("書きかけ");
    expect(h.next()).toBeUndefined();
  });

  it("returns undefined when empty", () => {
    const h = new CommandHistory();
    expect(h.previous("x")).toBeUndefined();
    expect(h.next()).toBeUndefined();
  });

  it("ignores blanks and consecutive duplicates, and resets the cursor on push", () => {
    const h = new CommandHistory();
    h.push("  ");
    h.push("look");
    h.push("look");
    expect(h.size).toBe(1);
    h.previous("");
    h.push("take");
    expect(h.previous("")).toBe("take");
  });

  it("keeps at most `limit` entries", () => {
    const h = new CommandHistory(2);
    ["1", "2", "3"].forEach((e) => h.push(e));
    expect(h.size).toBe(2);
    expect(h.previous("")).toBe("3");
    expect(h.previous("")).toBe("2");
    expect(h.previous("")).toBe("2");
  });
});
