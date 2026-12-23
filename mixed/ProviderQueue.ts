// One owner per destination. Dispose when leaving the page. Queue entries are
// origin-relative paths, never remote URLs or persisted relay capabilities.
import { AudioPlayer } from "nsh";
import { providerAudio } from "./ProviderSDK";

export class ProviderQueue {
  private generation = 0;
  private request?: AbortController;
  private player?: AudioPlayer;
  private closed = false;
  private paths: readonly string[];

  constructor(
    paths: readonly string[],
    private notify: (event: "playing" | "ended" | "error", index: number) => void,
  ) {
    this.paths = paths.slice();
  }

  async start(index = 0): Promise<void> {
    if (this.closed || !Number.isInteger(index) || index < 0 || index >= this.paths.length)
      throw new Error("Queue entry unavailable");
    this.stop();
    const id = this.generation;
    this.request = new AbortController();
    try {
      const asset = await providerAudio(this.paths[index], this.request.signal);
      if (id !== this.generation) return;
      const player = new AudioPlayer(asset);
      this.player = player;
      player.on("error", () => this.fail(id, index));
      player.on("end", () => {
        if (id !== this.generation) return;
        this.stop();
        const current = this.generation;
        this.notify("ended", index);
        if (current === this.generation && index + 1 < this.paths.length)
          void this.start(index + 1);
      });
      await player.play();
      if (id === this.generation) this.notify("playing", index);
    } catch {
      this.fail(id, index);
    }
  }

  private fail(id: number, index: number) {
    if (id !== this.generation) return;
    this.stop();
    this.notify("error", index);
  }

  pause() { this.player?.pause(); }
  async resume() {
    const id = this.generation;
    try {
      await this.player?.play();
    } catch (error) {
      // A stopped or replaced preview no longer owns this failure.
      if (id === this.generation) throw error;
    }
  }
  seek(seconds: number) {
    if (!Number.isFinite(seconds) || seconds < 0) throw new Error("Invalid time");
    this.player?.seek(seconds);
  }
  get position() { return this.player?.currentTime ?? 0; }
  stop() {
    ++this.generation;
    this.request?.abort();
    this.request = undefined;
    this.player?.dispose();
    this.player = undefined;
  }
  dispose() { this.closed = true; this.stop(); }
}
