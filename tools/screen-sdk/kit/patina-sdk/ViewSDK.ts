/** API 5 · Full desktop views. These are immutable render-time snapshots.
 * Attach the supplied commands directly to controls. Do not cache callbacks.
 * Omit any view to let the host render it. */
import type { ImageAsset, JSX } from "nsh";
import type { Services } from "./ServiceSDK";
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

/** Signed minutes relative to the cursor. Missing without a visible title. */
type Interval = Readonly<{
  startOffsetMinutes?: number;
  endOffsetMinutes?: number;
}>;
type GuideRow = Lineup["rows"][number] & Interval &
  /** Visual hint within this lease only. Fall back to position when absent.
   * Never bind commands, gestures or logos by this key. */
  Readonly<{ rowKey?: string }> &
  Readonly<{ next: Lineup["next"] & Interval }> &
  /** Every known programme near the cursor, in order, with the row's own and
   * `next` among them. It covers half an hour before the cursor to three hours
   * after, so a timeline draws these: `next` alone leaves short programmes'
   * rows empty. Missing from an older Patina. */
  Readonly<{ airings?: readonly (Lineup["next"] & Interval)[] }> &
  Readonly<{ playing?: boolean; logo?: () => JSX.Element; select?: Command; menu?: Command }>;
export type Guide = Omit<Lineup, "rows"> &
  Readonly<{
    rows: readonly GuideRow[];
    /** Only when explicitly granted by the shell for this guide lease. */
    services?: Services;
    /** Mounted views only. Supply a reactive reader for the actual current row. */
    mountedLogo?: (row: () => GuideRow | undefined) => JSX.Element;
    /** Presentation preference scoped to this mount, never a shared route. */
    compact?: boolean;
    toggleLayout?: Command;
    /** Current desktop rail. Absent while covered or navigation is unavailable. */
    navigation?: readonly Readonly<{
      label: string;
      icon: string | ImageAsset;
      selected: boolean;
      run: Command;
    }>[];
    timeline?: boolean;
    switchPage?: Command;
    /** Opens TV Guide from Home, or leaves it. Mounted guides only. The same
     * function while that route holds, so key its button by it. */
    pageRoute?: Command;
    home?: Command;
    addPlaylist?: Control;
    destinationFocus?: number;
    listFocus?: boolean;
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
    /** Visible native lists. The current one is selected without an action. */
    favorites?: Control;
    allChannels?: Control;
    favorite?: boolean;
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
      /** The playing channel's name, also when no row is that channel. */
      channel: string;
      focused: boolean;
      open?: Command;
    }>;
    openRail?: Command;
    closeColumns?: Command;
    /** Only with guideControls "keys", and only on a television. The guide moves
     * the focus everywhere but among its programmes: on the page without them
     * always, and beside them from Left at the earliest one. While active, every
     * key of this visit is here, oldest first: u, d, l and r, o for OK, m for
     * Menu, b for Back, g out of the groups to what lies left of them, and c for
     * a chosen group. Call leave to go back among the programmes, and root(true)
     * where Back leaves the app. A new entry starts a new visit. */
    controls?: Readonly<{ active: boolean; entry: number; keys: string; leave: Command; root: (at: boolean) => void }>;
    rowUp?: Command;
    rowDown?: Command;
    wheelRows?: (steps: number) => void;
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

/** Optional module exports. The host ignores these without a full Guide.
 * "backdrop" gives the guide the entire video plane, with explicit tuning.
 * "corner" keeps the picture of a backdrop guide in the preview rectangle, as
 * the Sports hub has it. Leave guide.preview clear and paint the rest. A host
 * without it still reports the whole window there.
 * "direct" returns from unobstructed live playback to the Guide without
 * consuming a Back press for a passive banner or leaving OS fullscreen.
 * Interactive controls and protective dialogs still take precedence.
 */
export type GuideOptions = Readonly<{
  /** Optional API 5 companion to views.guide. Mount once per active lease.
   * Read in reactive bindings. Identity is stable until the projection changes.
   * Replace press targets with each snapshot. Never route an old press by index. */
  mountedGuide?: (read: () => Guide) => JSX.Element | null;
  guideLayout?: "backdrop";
  guidePreview?: "corner";
  guideNavigation?: "shelf";
  guideReturn?: "direct";
  /** "keys" gives a mounted backdrop guide the keys of a television's remote, in
   * guide.controls, and keeps the picture in the top right corner of both
   * its pages. Export it only where the guide draws that focus. */
  guideControls?: "keys";
}>;
