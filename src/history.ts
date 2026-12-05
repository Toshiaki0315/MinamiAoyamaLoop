/** Shell-like input history navigated with the up/down arrow keys. */
export class CommandHistory {
  private entries: string[] = [];
  /** Index into `entries`; equal to `entries.length` when not browsing. */
  private cursor = 0;
  private draft = "";

  constructor(private readonly limit = 50) {}

  push(entry: string): void {
    const trimmed = entry.trim();
    if (trimmed && this.entries[this.entries.length - 1] !== trimmed) {
      this.entries.push(trimmed);
      if (this.entries.length > this.limit) this.entries.shift();
    }
    this.cursor = this.entries.length;
    this.draft = "";
  }

  /** Older entry (arrow up). Returns undefined when there is no history. */
  previous(draft: string): string | undefined {
    if (this.entries.length === 0) return undefined;
    if (this.cursor === this.entries.length) this.draft = draft;
    this.cursor = Math.max(0, this.cursor - 1);
    return this.entries[this.cursor];
  }

  /** Newer entry (arrow down). Returns the saved draft past the newest entry. */
  next(): string | undefined {
    if (this.cursor >= this.entries.length) return undefined;
    this.cursor += 1;
    if (this.cursor === this.entries.length) return this.draft;
    return this.entries[this.cursor];
  }

  get size(): number {
    return this.entries.length;
  }
}
