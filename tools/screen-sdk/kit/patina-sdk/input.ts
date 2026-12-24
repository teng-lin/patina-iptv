import { cleanup, computed, effect, platform, untracked, type PanEvent, type ViewRef, type WheelEvent } from "nsh";
import type { Command, Guide } from "./ViewSDK";

export type WheelOwner = "guide" | "native" | "blocked";

function defaultOwner(): WheelOwner {
  return platform.idiom === "phone" || platform.idiom === "pad" ? "native" : "guide";
}

/**
 * Mount once per guide lease. Bind scrollable={input.scrollable()} on Scroll
 * and onWheel={input.wheel()} on its inner rows View. A listener on Scroll
 * itself or above it is only an observer. Keep panActivation off this View.
 * Use cancel on external interruption. Never replay a stamped command.
 */
export function createGuideInput(read: () => Guide, owner: () => WheelOwner = defaultOwner) {
  let live = true;
  let carry = 0;
  let last = 0;
  let units: WheelEvent["deltaMode"] | undefined;
  let axis: "time" | "row" | "page" | undefined;
  const route = computed((): WheelOwner => {
    const f = read();
    return f.covered || f.columnsOpen || !f.rows.length || f.emptyMessage ? "blocked" : owner();
  });

  // Focus and channel source may change on every row. Keep only the fraction
  // across projections. Observe interruptions even if no wheel event arrives.
  function cancel() {
    carry = 0;
  }
  const context = computed(() => {
    const f = read();
    // keys only reports guide focus. Moving between the pointer and another
    // D-pad target can leave it false throughout the entire transition.
    return [
      route(), f.keys, f.preview.focused, f.destinationFocus, f.listFocus, f.addPlaylist?.focused,
      f.timeline, f.compact, f.columnsWidth, f.groups.label,
    ].join("/");
  });
  effect(() => { context(); cancel(); });
  effect(() => {
    const f = read();
    if (!carry) return;
    const row = carry > 0 ? f.rowDown : f.rowUp;
    const page = carry > 0 ? f.rowsDown : f.rowsUp;
    const time = carry > 0 ? f.later : f.earlier;
    if ((axis === "time" && !time) || (axis === "row" && !row) ||
        (axis === "page" && (row || !page))) cancel();
  });
  cleanup(() => { live = false; cancel(); });

  function handle(e: WheelEvent) {
    const { x, y } = e.delta;
    if (e.modifiers.control || e.modifiers.platform || !Number.isFinite(x) || !Number.isFinite(y)) {
      return cancel();
    }
    const horizontal = e.modifiers.shift || Math.abs(x) > Math.abs(y);
    // Shift redirects vertical motion to time. Preserve its distance even
    // when a touchpad reports a small sideways delta in the opposite direction.
    const distance = horizontal && Math.abs(x) >= Math.abs(y) ? x : y;
    if (!distance) return;
    const f = read();
    const row = distance > 0 ? f.rowDown : f.rowUp;
    const next = horizontal ? (distance > 0 ? f.later : f.earlier)
      : row ?? (distance > 0 ? f.rowsDown : f.rowsUp);
    if (!next) return cancel();
    const kind = horizontal ? "time" : row ? "row" : "page";
    // This is an idle reset, never a cooldown. Opposite signs start fresh.
    const now = Date.now();
    if (now < last || now - last > 220 || axis !== kind || units !== e.deltaMode ||
        carry * distance < 0) cancel();
    last = now;
    axis = kind;
    units = e.deltaMode;
    const unit = units === "lines" ? 1 : horizontal ? 50 : 28;
    const total = carry + distance;
    const steps = Math.trunc(total / unit);
    carry = total % unit;
    if (!steps) return;
    // API 5 has single steps. Only an explicit host extension accepts counts.
    const move = (f as Guide & { wheelRows?: (steps: number) => void }).wheelRows;
    if (kind === "row" && typeof move === "function") move(Math.max(-9, Math.min(9, steps)));
    else next();
  }

  const wheel = computed<((event: WheelEvent) => void) | undefined>(() => {
    // Retire captured listeners on context changes, never on a focus-only update.
    context();
    if (route() !== "guide") return undefined;
    const listener = (event: WheelEvent) => {
      if (live && wheel() === listener) handle(event);
    };
    return listener;
  });
  return Object.freeze({ wheel, scrollable: () => live && route() === "native", cancel });
}

/**
 * Share one arbiter across an input region. Pass a reactive availability
 * predicate (including cover and ownership). Call pan once per offer-keyed
 * responder. Gate both pan handlers with enabled() so an inactive view
 * yields to native scrolling. NSH chooses the responder via panActivation.
 * A cancelled end never commits. Cancel on blur or lifecycle loss.
 */
export function createInputArbiter(available: () => boolean) {
  let live = true;
  let current: object | undefined;
  function cancel() {
    current = undefined;
  }
  effect(() => { if (!available()) cancel(); });
  cleanup(() => { live = false; cancel(); });

  function focus(target: ViewRef | null | undefined) {
    if (live && !current && available()) target?.focus();
  }
  function pan(read: () => Command | undefined) {
    const token = {};
    const offer = untracked(read);
    let mounted = true;
    function valid() {
      return live && mounted && available() && !!offer && read() === offer;
    }
    function retire() {
      mounted = false;
      if (current === token) cancel();
    }
    effect(() => { if (read() !== offer) retire(); });
    cleanup(retire);
    return {
      enabled: valid,
      onPanStart(e: PanEvent) {
        if (!e.cancelled && !current && valid()) current = token;
      },
      onPanEnd(e: PanEvent) {
        if (current !== token) return;
        cancel();
        if (!e.cancelled && valid()) offer?.();
      },
    };
  }
  return Object.freeze({ focus, pan, cancel });
}
