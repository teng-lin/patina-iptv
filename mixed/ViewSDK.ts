/** API 5 · Full desktop views. These are immutable render-time snapshots.
 * Attach the supplied commands directly to controls. Do not cache callbacks.
 * Omit any view to let the host render it. */
import type { JSX } from "nsh";
import type { Shelf, Library, Palette, Lineup } from "./ScreenSDK";

export type Command = () => void;
export type Control = Readonly<{
  label: string;
  run?: Command;
  focused: boolean;
  selected: boolean;
  destructive: boolean;
}>;

/** Native search input and protective modals remain host-owned. */
export type Browse = Shelf &
  Readonly<{
    page: "browse";
    close: Control;
    tabs: readonly Control[];
    tools: readonly Control[];
    source: Control;
    category: Control;
    previousCategory?: Command;
    nextCategory?: Command;
    heroTitle: string;
    heroMetadata: string;
    status: string;
    searchVisible: boolean;
    loading: boolean;
    empty: boolean;
    emptyText: string;
    emptyAction: Control;
    retry: Control;
    loadMore: Control;
  }>;

export type Detail = Readonly<{
  kind: "movies" | "shows";
  page: "detail";
  theme: Palette;
  title: string;
  metadata: string;
  plot: string;
  close: Control;
  actions: readonly Control[];
  status: string;
  statusKind: string;
  focusArea: string;
  completed: boolean;
  positionSecs?: number | null;
  durationSecs?: number | null;
  seasons: readonly Control[];
  previousSeason?: Command;
  nextSeason?: Command;
  episodes: readonly (Control & {
    readonly select?: Command;
    readonly completed: boolean;
    readonly positionSecs?: number | null;
    readonly durationSecs?: number | null;
  })[];
  previousPage?: Command;
  nextPage?: Command;
}>;

export type Recordings = Library &
  Readonly<{
    title: string;
    close: Control;
    status: string;
    error: string;
    emptyMessage: string;
    requirements: string;
    focusedTitle: string;
    focusedStatus: string;
    actions: readonly Control[];
    returnToPlayer?: Control;
    notice?: Readonly<{
      title: string;
      description: string;
      lines: readonly string[];
    }>;
  }>;

type GuideRow = Lineup["rows"][number] &
  Readonly<{ select?: Command; menu?: Command }>;
export type Guide = Omit<Lineup, "rows"> &
  Readonly<{
    rows: readonly GuideRow[];
    channel: string;
    title: string;
    description: string;
    timeSpan: string;
    source: string;
    emptyMessage: string;
    emptyAction: Control;
    menu: Control;
    now: Control;
    groups: Control;
    state: string;
    covered: boolean;
    columnsOpen: boolean;
    columnsWidth: number;
    preview: Readonly<{
      x: number;
      y: number;
      width: number;
      height: number;
      playing: boolean;
      focused: boolean;
      open?: Command;
    }>;
    openRail?: Command;
    closeColumns?: Command;
    rowsUp?: Command;
    rowsDown?: Command;
    earlier?: Command;
    later?: Command;
  }>;

/** Each registered view owns the entire browse area, including empty states.
 * A null return withdraws that view and restores built-in rendering. */
export type Views = Readonly<{
  movies?: (frame: Browse | Detail) => JSX.Element | null;
  shows?: (frame: Browse | Detail) => JSX.Element | null;
  recordings?: (frame: Recordings) => JSX.Element | null;
  guide?: (frame: Guide) => JSX.Element | null;
}>;
