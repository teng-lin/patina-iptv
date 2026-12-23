import { cleanup, effect, type ViewRef } from "nsh";

export type GuideMode = "touch" | "remote" | "pointer";

export interface GuideLayout {
  readonly mode: GuideMode;
  readonly width: number;
  readonly height: number;
  readonly compact: boolean;
  readonly wide: boolean;
  readonly short: boolean;
  readonly target: number;
  readonly insetX: number;
  readonly insetY: number;
  readonly gap: number;
  readonly rowHeight: number;
  readonly rowPitch: number;
  readonly channelWidth: number;
  readonly menuWidth: number;
  readonly programWidth: number;
  readonly showNext: boolean;
  readonly nextWidth: number;
  readonly headerHeight: number;
  readonly viewportWidth: number;
  readonly viewportHeight: number;
  readonly visibleRows: number;
  readonly fits: boolean;
}

function points(value: number): number {
  return Number.isFinite(value) ? Math.max(0, Math.floor(value)) : 0;
}

/**
 * Pass the available content box in points, after system insets and sidebars.
 * The header includes its bottom gap. Rows have a gap only between neighbours.
 * Hide the header if its height is zero. When !fits, omit the interactive grid.
 */
export function layoutFor(width: number, height: number, mode: GuideMode): GuideLayout {
  width = points(width);
  height = points(height);
  const target = mode === "remote" ? 52 : mode === "touch" ? 48 : 44;
  const short = height < 480;
  const wide = width >= 740 && !short;
  const gap = wide ? 8 : 6;
  const minimumWidth = 3 * target + 2 * gap;
  const insetX = Math.min(wide ? 24 : 10, Math.max(0, Math.floor((width - minimumWidth) / 2)));
  const insetY = Math.min(short ? 4 : 10, Math.max(0, Math.floor((height - target) / 2)));
  const viewportWidth = width - insetX * 2;
  const innerHeight = height - insetY * 2;
  const headerHeight = innerHeight >= 2 * target + gap ? target + gap : 0;
  const viewportHeight = innerHeight - headerHeight;
  const fits = viewportWidth >= minimumWidth && viewportHeight >= target;
  const rowHeight = fits ? Math.min(viewportHeight, short ? 60 : wide ? 66 : 76) : 0;
  const rowPitch = fits ? rowHeight + gap : 0;
  const menuWidth = fits ? target : 0;
  const channelWidth = fits
    ? Math.min(wide ? 142 : 82, viewportWidth - 2 * (target + gap))
    : 0;
  const remaining = fits ? viewportWidth - channelWidth - menuWidth - 2 * gap : 0;
  const showNext = fits && wide;
  const nextWidth = showNext ? Math.floor((remaining - gap) * 0.4) : 0;
  const programWidth = showNext ? remaining - gap - nextWidth : remaining;
  const visibleRows = fits ? Math.floor((viewportHeight + gap) / rowPitch) : 0;
  return {
    mode, width, height, compact: !wide, wide, short, target, insetX, insetY, gap,
    rowHeight, rowPitch, channelWidth, menuWidth, programWidth, showNext, nextWidth,
    headerHeight, viewportWidth, viewportHeight, visibleRows, fits,
  };
}

/**
 * Call once in each mounted Scroll row. Bind ref and onLayout to its visual root.
 * Keep keyed command targets separate. Also invoke onLayout for the focused row
 * when the viewport alone resizes without changing the row's own bounds.
 */
export function revealRow(focused: () => boolean) {
  let node: ViewRef | null = null;
  let placed = false;
  let disposed = false;
  let pending: number | undefined;
  function cancel() {
    if (pending !== undefined) cancelAnimationFrame(pending);
    pending = undefined;
  }
  function reveal() {
    if (!disposed && focused() && placed) {
      node?.reveal({ horizontal: "nearest", vertical: "nearest", animated: false });
    }
  }
  effect(reveal);
  cleanup(() => {
    cancel();
    disposed = true;
    node = null;
  });
  return {
    ref(next: ViewRef | null) {
      if (disposed || node === next) return;
      cancel();
      node = next;
      placed = false;
    },
    onLayout() {
      if (!node) return;
      placed = true;
      if (!focused()) return;
      reveal();
      // After a resize the Scroll can still clamp to its previous content size.
      // Coalesce layout notifications and recheck current focus after commit.
      if (pending === undefined) {
        pending = requestAnimationFrame(() => {
          pending = undefined;
          reveal();
        });
      }
    },
  };
}
