/** Patina layout API 4. Import types only. Each callback paints one bounded
 * snapshot. Keep host commands on their original controls, never cache them. */
import type { JSX } from "nsh";
import type { Capture, GuideRow, MediaCard } from "./SurfaceSDK";

export type Palette = Readonly<{
  accent: string;
  background: string;
  text: string;
  muted: string;
}>;

/** Offsets are zero based. A page count does not imply the end of a provider catalog. */
type Page = Readonly<{
  offset: number;
  total: number;
  previousPage?: () => void;
  nextPage?: () => void;
}>;

export type Shelf = Page &
  Readonly<{
    kind: "movies" | "shows";
    theme: Palette;
    /** Follow the native column count so remote focus and geometry agree. */
    columns: number;
    /** More content is available through the host's Load more control. */
    hasMore: boolean;
    /** select opens native details subject to current authorization. */
    cards: readonly MediaCard[];
  }>;

export type Lineup = Readonly<{
  kind: "guide";
  theme: Palette;
  time: string;
  /** Remote navigation is still owned by the guide. Pointer input restores the native grid. */
  keys: boolean;
  rows: readonly (GuideRow & {
    readonly next: Readonly<{ title: string; timeSpan: string }>;
  })[];
  next: Readonly<{ title: string; timeSpan: string }>;
}>;

export type Library = Page &
  Readonly<{
    kind: "recordings";
    theme: Palette;
    active: number;
    items: readonly (Capture & {
      readonly select?: () => void;
      readonly options?: () => void;
    })[];
  }>;

/** Export only the collections you want to replace. Returning null declines a
 * surface for the remainder of this run. Host controls remain responsible
 * for policy, playback, search, destructive actions and navigation. */
export type Screens = Readonly<{
  movies?: (shelf: Shelf) => JSX.Element | null;
  shows?: (shelf: Shelf) => JSX.Element | null;
  guide?: (lineup: Lineup) => JSX.Element | null;
  recordings?: (library: Library) => JSX.Element | null;
}>;
