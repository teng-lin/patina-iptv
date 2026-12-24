// Patina's own News page: an optional rail entry beside the built-in guide,
// Cinema and UHF. It is not a plugin. It draws the guide's current list and
// gets no channel or media catalog.
import { computed, signal, untracked } from "nsh";
import type { GuideHeaderCommand, GuideHeaderFrame } from "./native";
import type { DestinationFrame, Destination } from "./DestinationSDK";
import { newsAvailable, newsEnabled } from "./NewsSetting";
import { destinations } from "./ScreenSlot";
import type { Guide } from "./ViewSDK";

/** The part of a Guide that News may use. Read it only inside bindings. */
export type NewsFrame = Pick<
  Guide,
  "theme" | "time" | "rows" | "state" | "emptyMessage" | "emptyAction" | "covered"
  | "rowUp" | "rowDown" | "rowsUp" | "rowsDown"
> & Readonly<{
  /** The native list these rows come from. */
  listName: string;
  /** Spread on a control so that Back gives it the keyboard focus again. */
  focusable: NonNullable<DestinationFrame["focusable"]>;
}>;

// A new object for each installed package, so changing the guide closes the page.
const entry = computed<Destination | undefined>(() => {
  const installed = destinations();
  // A package may already bring a News page of its own.
  if (!newsAvailable() || !newsEnabled() || installed.some((d) => d.id === "news")) return;
  return Object.freeze({ id: "news", title: "News", items: Object.freeze([]), render: () => null! });
});

/** Reactive. The rail entry, only in the main window. */
export const newsEntry = (surface: number) => (surface === 0 ? entry() : undefined);

const open = signal(false);
export const newsOpen = (on: boolean) => open.set(on);

/** Adds the request for guide rows under the built-in guide to the custom
 * surfaces. Native code grants it only while it holds the page's ticket. */
export const withNews = (surfaces: string) =>
  open() ? [surfaces, "news-rows"].filter(Boolean).join(",") : surfaces;

/** Each update replaces the page's controls, because a press belongs to one
 * offer. Gives the keyboard focus to the new control with the same key. */
export function keepFocus(
  live: () => boolean,
  focusable: NewsFrame["focusable"],
): Readonly<{ focusable: NewsFrame["focusable"]; release: () => void }> {
  let held: string | undefined;
  return {
    /** Call when a control outside the page takes the focus. */
    release: () => { held = undefined; },
    focusable(key) {
      const own = focusable(key);
      return {
        ref(node) {
          own.ref(node);
          if (node && held === key) requestAnimationFrame(() => {
            if (held === key && untracked(live)) node.focus();
          });
        },
        onFocus() {
          held = key;
          own.onFocus();
        },
      };
    },
  };
}

export function newsFrame(
  guide: () => GuideHeaderFrame,
  live: () => boolean,
  page: Readonly<{
    theme: () => NewsFrame["theme"];
    focusable: NewsFrame["focusable"];
    send: (command: GuideHeaderCommand) => void;
    close: () => void;
  }>,
): () => NewsFrame {
  const read = computed<NewsFrame>(() => {
    const f = guide();
    const full = f.full;
    const shown = live() && f.visible && !!full?.active && !full.covered;
    // Each command belongs to the snapshot that offered it.
    const command = (action: number, leave = false) =>
      !shown || !action ? undefined : () => {
        if (!untracked(live) || untracked(read) !== snapshot) return;
        page.send({ surface: f.surface, mount: f.mount, version: f.version, action });
        // Closing withdraws the rows of the built-in guide, so it comes second.
        if (leave) page.close();
      };
    const snapshot: NewsFrame = Object.freeze({
      theme: page.theme(),
      focusable: page.focusable,
      covered: !shown,
      state: shown ? full.state : "loading",
      listName: shown ? full.listName : "",
      time: shown ? f.lineupTime || f.rulerDateTime : "",
      emptyMessage: shown ? f.emptyMessage : "",
      emptyAction: Object.freeze({
        label: shown ? f.emptyActionLabel : "",
        run: command(f.emptyAction, true),
        focused: false, selected: false, destructive: false,
      }),
      rowUp: command(full?.rowUp),
      rowDown: command(full?.rowDown),
      rowsUp: command(full?.rowsUp),
      rowsDown: command(full?.rowsDown),
      rows: Object.freeze((shown ? f.lineup : []).map((row) => Object.freeze({
        rowKey: row.state === "unavailable" ? undefined : row.rowKey || undefined,
        channel: row.channel,
        title: row.title,
        timeSpan: row.timeSpan,
        state: row.state,
        live: row.live,
        playing: row.playing,
        focused: row.focused,
        startOffsetMinutes: row.startOffsetMinutes ?? undefined,
        endOffsetMinutes: row.endOffsetMinutes ?? undefined,
        next: Object.freeze({
          title: row.next.title,
          timeSpan: row.next.timeSpan,
          startOffsetMinutes: row.next.startOffsetMinutes ?? undefined,
          endOffsetMinutes: row.next.endOffsetMinutes ?? undefined,
        }),
        select: command(row.select, true),
        menu: command(row.menu, true),
      }))),
    });
    return snapshot;
  });
  return read;
}
