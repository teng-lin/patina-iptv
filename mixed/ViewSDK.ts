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

export type BrowseTitle = Shelf["cards"][number] &
  /** The year and the rating, as far as the provider gave them. `poster` is for
   * `BrowseGrid.poster`, 0 without one. */
  Readonly<{ note: string; poster: number }>;
/** Every title by its place, from 0 to `count`, in rows of `columns`. `show(first)`
 * asks for the titles from `first`, and `at` gives them once they are here: a few
 * screens. Near the end of the list it also loads more of them. The selection, at
 * `focus`, and the picture stay. */
export type BrowseGrid = Readonly<{
  count: number;
  columns: number;
  focus?: number;
  at: (place: number) => BrowseTitle | undefined;
  show: (first: number) => void;
  /** Fills its parent with the poster of the title at `place`. It follows both,
   * so a cell that goes on to another title keeps its node. */
  poster: (place: () => number, poster: () => number) => JSX.Element;
  /** The categories, `Continue watching` and all titles first. */
  categories: readonly Control[];
}>;

/** Native search input and protective modals remain host-owned. */
export type Browse = Shelf &
  Readonly<{
    page: "browse";
    close: Control;
    /** `id` names a page of titles whatever the language. */
    tabs: readonly (Control & { readonly id?: "movies" | "shows" })[];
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
    /** For a package with `mediaGrid`. Mounted views only. */
    grid?: BrowseGrid;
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
/** Every channel of the list by its place, from 0 to `count`. `show(first)` asks
 * for the rows from `first`, and `at` gives them once they are here: a screenful
 * and some more. It only reads. The focus, at `focus`, and the picture stay. */
export type GuideList = Readonly<{
  count: number;
  focus: number;
  at: (place: number) => GuideRow | undefined;
  show: (first: number) => void;
}>;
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
      /** Stands at the bottom of Patina's own panel. */
      bottom?: boolean;
      run: Command;
    }>[];
    timeline?: boolean;
    switchPage?: Command;
    /** Opens TV Guide from Home, or leaves it. Mounted guides only. The same
     * function while that route holds, so key its button by it. */
    pageRoute?: Command;
    home?: Command;
    addPlaylist?: Control;
    /** One more than the index in `navigation` that has the focus. */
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
      focused: boolean;
      open?: Command;
    }>;
    openRail?: Command;
    closeColumns?: Command;
    rowUp?: Command;
    rowDown?: Command;
    wheelRows?: (steps: number) => void;
    /** For a timeline that scrolls by itself. Mounted guides only. */
    list?: GuideList;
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

/** The sections of Patina's navigation panel, for a rail drawn by the package.
 * Label every item for screen readers. Call `run` only from the drawn frame. */
export type SectionRail = Readonly<{
  width: number;
  items: readonly Readonly<{
    label: string;
    icon: string | ImageAsset;
    selected: boolean;
    focused: boolean;
    /** Stands at the bottom of Patina's own panel. */
    bottom: boolean;
    run: Command;
  }>[];
}>;

/** One entry of the list of channel groups. A playlist has `expanded`, and
 * `choose` opens or closes it. `more` opens that entry's own options. */
export type GroupEntry = Readonly<{
  name: string;
  expanded?: boolean;
  selected: boolean;
  choose: Command;
  more?: Command;
}>;
/** `focused` follows the arrow keys, which Patina reads. Keep it in sight. Mark
 * it only while `keys` is set. `overPlayer` means full-screen video is behind. */
export type GroupList = Readonly<{
  title: string;
  closeLabel: string;
  moreLabel: string;
  overPlayer: boolean;
  keys: boolean;
  focused: number;
  entries: readonly GroupEntry[];
  close: Command;
}>;
export type PopupRow = Readonly<{
  kind: "heading" | "info" | "item";
  title: string;
  detail: string;
  focused: boolean;
  checked?: boolean;
  /** Absent where the row is shown but cannot be used now. */
  run?: Command;
  more?: Command;
}>;
/** `back` leaves this menu, for a press beside it. */
export type PopupMenu = Readonly<{ title: string; rows: readonly PopupRow[]; back: Command }>;
/** Colors as "#RRGGBB". Patina places its own rows of the page for changing the
 * order on `panel`, a dark color. `focus` and `accent` must be light. */
export type PopupLook = Readonly<{
  panel: string;
  text: string;
  muted: string;
  button: string;
  focus: string;
  focusText: string;
  accent: string;
  radius: number;
}>;
/** How a backdrop guide draws the lists that open over it. Patina keeps their
 * contents, keys and rules. `groups` is mounted once and reads the list. `menu`
 * is drawn again for each change. `look` opens the page for changing the order
 * in the whole window. Without a part, or after an error in it, Patina's is used. */
export type Popups = Readonly<{
  look: PopupLook;
  groups?: (list: () => GroupList) => JSX.Element | null;
  menu?: (menu: PopupMenu) => JSX.Element | null;
}>;

/** Optional module exports. The host ignores these without a full Guide.
 * "backdrop" gives the guide the entire video plane, with explicit tuning.
 * "corner" keeps the picture of a backdrop guide in the preview rectangle, as
 * the Sports hub has it. Leave guide.preview clear and paint the rest. A host
 * without it still reports the whole window there.
 * A backdrop guide has its own Home and draws `guide.navigation` on it. Back
 * then belongs to the host, and is the same from every section: it closes the
 * section or drawer onto the guide, goes from TV Guide to Home, and ends
 * there on every device. It never opens Patina's own panel.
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
  /** For a backdrop guide with a mounted view. Patina then never lays its own
   * panel over Live TV: the page draws `guide.navigation` and marks
   * `guide.destinationFocus` in every layout. The Sports hub shows this rail in
   * place of the panel. A null return or an error restores Patina's panel. */
  sectionRail?: (rail: SectionRail) => JSX.Element | null;
  /** With `"hidden"` the Sports hub leaves that rail out, and its room, until a
   * key goes to the sections. */
  sectionRailAtRest?: "hidden";
  /** The mounted Movies and Shows pages scroll all their posters, by `Browse.grid`. */
  mediaGrid?: "posters";
  /** For a backdrop guide that draws `guide.navigation` across its top. Patina
   * then never opens its own panel over the guide, for any key, gesture or
   * button. The keys go to that menu instead, so mark `guide.destinationFocus`
   * in it. A guide with neither this nor `sectionRail` keeps Patina's panel,
   * which is then the only way to the other sections. */
  sectionMenu?: "top";
  /** `guide.rows` holds nine channels. With `"fill"` it holds enough to reach the
   * bottom of the window, up to 32, for rows at least 56 points tall. Put them in
   * a scroll view and keep the focused one in sight. */
  guideRows?: "fill";
  guideReturn?: "direct";
  popups?: Popups;
}>;
