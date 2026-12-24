import { computed } from "nsh";
import type { Command, Guide } from "./ViewSDK";

/** Mount once per guide. A slot is a position, never a channel or gesture ID. */
export function createGuide(read: () => Guide) {
  const time = computed(() => read().time);
  const count = computed(() => read().rows.length);
  const covered = computed(() => read().covered);
  // Keep the browsed item for details when the pointer or a finger takes over.
  const showKeys = computed(() => read().keys && !read().covered && !read().columnsOpen);
  const focusIndex = computed(() => read().rows.findIndex(row => row.focused));

  // Own the field memos here, not in the first (possibly transient) row caller.
  // A focus move invalidates only bindings whose scalar result changed.
  const fields = computed(() => Array.from({ length: count() }, (_, index) => {
    const item = () => read().rows[index];
    return {
      channel: computed(() => item()?.channel ?? ""),
      title: computed(() => item()?.title ?? ""),
      focused: computed(() => !!item()?.focused),
      playing: computed(() => !!item()?.playing),
      nextTitle: computed(() => item()?.next.title ?? ""),
    };
  }));

  function slot(index: number) {
    // Read the original command and cover flag together. The transport can
    // retire a lease synchronously, even after reactive cleanup. Pass these
    // accessors to an offer-keyed control, never dispatch by index on release.
    function offer(key: "select" | "menu"): Command | undefined {
      const frame = read();
      return frame.covered || frame.columnsOpen ? undefined : frame.rows[index]?.[key];
    }
    return Object.freeze({
      visible: () => fields()[index] !== undefined,
      channel: () => fields()[index]?.channel() ?? "",
      title: () => fields()[index]?.title() ?? "",
      focused: () => fields()[index]?.focused() ?? false,
      keyFocused: () => showKeys() && (fields()[index]?.focused() ?? false),
      playing: () => fields()[index]?.playing() ?? false,
      nextTitle: () => fields()[index]?.nextTitle() ?? "",
      select: () => offer("select"),
      menu: () => offer("menu"),
    });
  }

  const slots = new Map<number, ReturnType<typeof slot>>();
  function row(index: number) {
    let entry = slots.get(index);
    if (!entry) {
      entry = slot(index);
      slots.set(index, entry);
    }
    return entry;
  }
  return Object.freeze({ time, count, covered, focusIndex, row });
}
