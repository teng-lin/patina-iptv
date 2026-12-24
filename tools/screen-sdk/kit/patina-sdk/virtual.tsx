import {
  cleanup,
  computed,
  effect,
  List,
  signal,
  Text,
  View,
  type JSX,
  type ListRef,
  type ReadonlyListSource,
  type StyleProp,
  type ViewStyle,
  type ViewToken,
  type WheelEvent,
} from "nsh";
import { OfferButton } from "./targets";
import type { Command, Guide } from "./ViewSDK";

export interface VirtualRow {
  /** Stable logical identity for this row (never a recycled cell index). */
  readonly key: string;
  readonly channel: string;
  readonly title: string;
  readonly timeSpan?: string;
  readonly focused: boolean;
  readonly playing?: boolean;
  readonly live?: boolean;
  readonly nextTitle?: string;
  /** Current host-issued select offer; undefined when unavailable or retired. */
  readonly select?: Command;
  /** Current host-issued menu/options offer; undefined when unavailable or retired. */
  readonly menu?: Command;
}

export interface VisibleRange {
  /** First visible logical row index, or -1 when nothing is visible. */
  readonly start: number;
  /** Last visible logical row index (inclusive), or -1 when nothing is visible. */
  readonly end: number;
  /** Number of currently viewable rows. */
  readonly count: number;
}

export interface VirtualRowSlot {
  readonly index: () => number;
  readonly key: () => string;
  readonly channel: () => string;
  readonly title: () => string;
  readonly timeSpan: () => string;
  readonly focused: () => boolean;
  readonly playing: () => boolean;
  readonly live: () => boolean;
  readonly nextTitle: () => string;
  readonly covered: () => boolean;
  /** Live offer accessor; returns undefined when covered, out-of-range, or retired. */
  readonly select: () => Command | undefined;
  /** Live offer accessor; returns undefined when covered, out-of-range, or retired. */
  readonly menu: () => Command | undefined;
  /** Accessible row label combining channel and programme title. */
  readonly label: () => string;
}

export interface VirtualGuideSource {
  readonly length: number;
  /** Read row data at logical index (0 <= index < length). Called only for mounted/viewable rows. */
  at(index: number): VirtualRow;
  /** Optional focused logical row index (-1 or undefined when none). */
  readonly focusIndex?: number;
  /**
   * Identity of the focused row, for a source whose window slides under a
   * steady focusIndex. When given, a new identity centers the row. A
   * layout hint only: it never selects a row or authorizes a command.
   */
  readonly focusId?: string;
  /** When true, all interactive row offers retire immediately and scrolling locks. */
  readonly covered?: boolean;
  /** Optional host-owned page/edge callbacks (no new loader or mock authority). */
  readonly onPageStart?: () => void;
  readonly onPageEnd?: () => void;
}

export interface VirtualGuideHandle {
  scrollToRow(index: number, options?: { animated?: boolean; viewPosition?: number }): void;
  visibleRange(): VisibleRange;
  mountedCount(): number;
}

export interface VirtualGuideProps {
  /** Reactive source snapshot (supports 10k+ rows via lazy at(index) without scanning). */
  source: () => VirtualGuideSource;
  /** Fixed row height in points (must be > 0). */
  rowHeight: number | (() => number);
  /** Fixed vertical spacing between rows in points (default 0; pitch = rowHeight + rowGap). */
  rowGap?: number | (() => number);
  /** Optional testID for the underlying NSH List. */
  testID?: string;
  /** Optional style for the underlying NSH List (defaults to { flex: 1, minHeight: 0 }). */
  style?: StyleProp<ViewStyle>;
  /** Optional scrollability hook (wire pW createGuideInput(read).scrollable()). */
  scrollable?: () => boolean;
  /**
   * Optional one-owner wheel listener attached to the inner row View only
   * (never on List or an ancestor, preserving pW input arbitration).
   */
  onRowWheel?: () => ((e: WheelEvent) => void) | undefined;
  /** Called whenever the visible logical row range changes. */
  onVisibleRangeChange?: (range: VisibleRange) => void;
  /** Called when approaching the start edge (falls back to source().onPageStart). */
  onEdgeStart?: () => void;
  /** Called when approaching the end edge (falls back to source().onPageEnd). */
  onEdgeEnd?: () => void;
  /** Viewport threshold for edge delivery (default 1). */
  edgeThreshold?: number;
  /** Rendered when source().length === 0. */
  empty?: () => JSX.Element;
  /** Optional custom presentation renderer inside each row's OfferButton. */
  renderRow?: (slot: VirtualRowSlot) => JSX.Element;
  /** Optional handle ref exposing scrollToRow, visibleRange, and mountedCount. */
  ref?: (handle: VirtualGuideHandle | null) => void;
}

interface RowEntry {
  readonly index: number;
  readonly key: string;
}

const EMPTY_RANGE: VisibleRange = Object.freeze({ start: -1, end: -1, count: 0 });

function positivePoints(value: number, fallback: number): number {
  return Number.isFinite(value) && value > 0 ? Math.floor(value) : fallback;
}

function nonNegativePoints(value: number): number {
  return Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

function sameRange(a: VisibleRange, b: VisibleRange): boolean {
  return a.start === b.start && a.end === b.end && a.count === b.count;
}

/**
 * Adapts a standard API 5 Guide snapshot reader into a VirtualGuideSource.
 * Does not wire rowsUp/rowsDown to automatic list edge paging because those
 * commands move the host's selection and NSH fires onLoadMore on short pages.
 */
export function virtualSourceFromGuide(
  read: () => Guide,
  options?: { keyOf?: (row: Guide["rows"][number], index: number) => string },
): () => VirtualGuideSource {
  const keyOf = options?.keyOf ?? ((row, index) => `${index}:${row.channel}`);
  return computed<VirtualGuideSource>(() => {
    const frame = read();
    const rows = frame.rows;
    const covered = frame.covered || frame.columnsOpen;
    return {
      length: rows.length,
      focusIndex: rows.findIndex((r) => r.focused),
      covered,
      at(index: number): VirtualRow {
        const row = rows[index];
        return {
          key: keyOf(row, index),
          channel: row.channel,
          title: row.title,
          timeSpan: row.timeSpan,
          focused: row.focused,
          playing: row.playing,
          live: row.live,
          nextTitle: row.next.title,
          select: covered ? undefined : row.select,
          menu: covered ? undefined : row.menu,
        };
      },
    };
  });
}

export interface GuideWindow {
  /** Feed this to VirtualGuide. It has no edge callbacks, so layout and scrolling send nothing. */
  readonly source: () => VirtualGuideSource;
  /**
   * The host's current commands: one row, or one page of nine clamped at the
   * ends. Send one per input and read it again for the next. Undefined means
   * the move is unavailable now: at that end of the list, or while the guide
   * is covered or its columns are open.
   */
  readonly rowUp: () => Command | undefined;
  readonly rowDown: () => Command | undefined;
  readonly pageUp: () => Command | undefined;
  readonly pageDown: () => Command | undefined;
  /** Changes when the guide is covered or uncovered, or its columns open or close. */
  readonly epoch: () => number;
}

export type GuideMove = "rowUp" | "rowDown" | "pageUp" | "pageDown";

/**
 * Walks a lineup of any length through the host's sliding window of rows.
 * Opt in with explicit controls for the four commands. Each one moves the
 * viewer's real guide selection, so none runs on mount, scroll or cleanup.
 * Rows keep their cells by rowKey, and the focused row stays in view.
 */
export function createGuideWindow(read: () => Guide): GuideWindow {
  // The prefixes keep a host token from matching a position.
  const adapted = virtualSourceFromGuide(read, {
    keyOf: (row, index) => (row.rowKey ? `row:${row.rowKey}` : `slot:${index}`),
  });
  const source = computed<VirtualGuideSource>(() => {
    const rows = adapted();
    const focused = read().rows[rows.focusIndex ?? -1];
    return {
      ...rows,
      focusId: focused && (focused.rowKey
        ? `row:${focused.rowKey}`
        : `slot:${rows.focusIndex}:${focused.channel}`),
    };
  });
  const offer = (name: "rowUp" | "rowDown" | "rowsUp" | "rowsDown") => () => {
    const frame = read();
    return frame.covered || frame.columnsOpen ? undefined : frame[name];
  };
  const blocked = computed(() => read().covered || read().columnsOpen);
  let epochs = 0;
  const epoch = computed(() => {
    blocked();
    return ++epochs;
  });
  return Object.freeze({
    source,
    epoch,
    rowUp: offer("rowUp"),
    rowDown: offer("rowDown"),
    pageUp: offer("rowsUp"),
    pageDown: offer("rowsDown"),
  });
}

/**
 * A control for one move. Unlike OfferButton it keeps its view, and so the
 * keyboard's place, while the window moves. That is safe only because a move
 * is relative: a press sends the command offered when it completes. A press
 * begun before a cover is dropped with the view. Place it in a sized parent.
 */
export function GuideMoveButton(props: {
  window: GuideWindow;
  move: GuideMove;
  label: () => string;
  testID: string;
  children?: JSX.Element;
}): JSX.Element {
  const command = () => props.window[props.move]();
  return (
    <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
      <View accessibilityElementsHidden style={{ flex: 1, pointerEvents: "none" }}>
        {props.children}
      </View>
      <Each of={[props.window.epoch()]} key={(epoch) => epoch}>
        {() => (
          <View
            testID={props.testID}
            accessible
            role="button"
            accessibilityLabel={props.label()}
            accessibilityState={{ disabled: !command() }}
            onPress={() => command()?.()}
            style={{ position: "absolute", top: 0, bottom: 0, left: 0, right: 0 }}
          />
        )}
      </Each>
    </View>
  );
}

function defaultRowPresentation(slot: VirtualRowSlot): JSX.Element {
  return (
    <View
      style={{
        flex: 1,
        flexDirection: "row",
        alignItems: "center",
        paddingHorizontal: 14,
        gap: 10,
      }}
    >
      <Text style={{ fontSize: 16, fontWeight: "600", numberOfLines: 1, flexShrink: 0 }}>
        {() => (slot.focused() ? "› " : "") + slot.channel()}
      </Text>
      <Text style={{ fontSize: 15, numberOfLines: 1, flex: 1 }}>
        {() => slot.title() || slot.channel()}
      </Text>
    </View>
  );
}

/**
 * Fixed-pitch virtualized guide list backed by pinned NSH <List>.
 * Keeps mounted node count bounded for 10,000+ rows, preserves stable logical
 * identity via keyExtractor, retires offers per command identity via OfferButton,
 * tracks visible range, reveals focus changes, and delivers start/end edge signals.
 */
export function VirtualGuide(props: VirtualGuideProps): JSX.Element {
  const rowHeight = computed(() =>
    positivePoints(
      typeof props.rowHeight === "function" ? props.rowHeight() : props.rowHeight,
      60,
    ),
  );
  const rowGap = computed(() =>
    nonNegativePoints(
      typeof props.rowGap === "function" ? props.rowGap() : (props.rowGap ?? 0),
    ),
  );
  const pitch = computed(() => rowHeight() + rowGap());
  const covered = computed(() => !!props.source().covered);
  const isScrollable = computed(() => {
    if (covered()) return false;
    return props.scrollable ? props.scrollable() : true;
  });

  const visibleRange = signal<VisibleRange>(EMPTY_RANGE);
  let liveMounted = 0;
  let listRef: ListRef | null = null;
  let lastRevealedFocus = -1;
  let lastFocusId: string | undefined;

  // Build a lazy ReadonlyListSource so 10,000+ rows never allocate or scan an array.
  const listSource = computed<ReadonlyListSource<RowEntry>>(() => {
    const src = props.source();
    const len = Math.max(0, Math.floor(src.length));
    return {
      length: len,
      at(index: number): RowEntry {
        const row = src.at(index);
        return { index, key: row.key };
      },
    };
  });

  function scrollToRow(
    index: number,
    options?: { animated?: boolean; viewPosition?: number },
  ) {
    const len = props.source().length;
    if (!listRef || len <= 0) return;
    const clamped = Math.max(0, Math.min(len - 1, Math.floor(index)));
    listRef.scrollToIndex({
      index: clamped,
      animated: options?.animated ?? false,
      viewPosition: options?.viewPosition ?? 0.5,
    });
  }

  function revealFocusIfNeeded() {
    const src = props.source();
    const focus = src.focusIndex ?? -1;
    if (src.covered || focus < 0 || focus >= src.length) {
      lastRevealedFocus = -1;
      lastFocusId = undefined;
      return;
    }
    if (src.focusId !== undefined) {
      // The index can stay the same while the row changes, so go by identity.
      // The visible range may still describe the rows before the move.
      if (!listRef || src.focusId === lastFocusId) return;
      lastFocusId = src.focusId;
      listRef.scrollToIndex({ index: focus, animated: false, viewPosition: 0.5 });
      return;
    }
    if (focus === lastRevealedFocus) return;
    const range = visibleRange();
    const inView = range.count > 0 && focus >= range.start && focus <= range.end;
    lastRevealedFocus = focus;
    if (!inView && listRef) {
      listRef.scrollToIndex({ index: focus, animated: false, viewPosition: 0.5 });
    }
  }

  effect(revealFocusIfNeeded);

  const handle: VirtualGuideHandle = Object.freeze({
    scrollToRow,
    visibleRange: () => visibleRange(),
    mountedCount: () => liveMounted,
  });

  props.ref?.(handle);
  cleanup(() => {
    listRef = null;
    props.ref?.(null);
  });

  function handleViewableChange(info: {
    viewableItems: ViewToken<RowEntry>[];
    changed: ViewToken<RowEntry>[];
  }) {
    const items = info.viewableItems;
    let next: VisibleRange = EMPTY_RANGE;
    if (items.length > 0) {
      let start = items[0].index;
      let end = items[0].index;
      for (let i = 1; i < items.length; i++) {
        const idx = items[i].index;
        if (idx < start) start = idx;
        if (idx > end) end = idx;
      }
      next = Object.freeze({ start, end, count: items.length });
    }
    if (!sameRange(visibleRange(), next)) {
      visibleRange.set(next);
      props.onVisibleRangeChange?.(next);
    }
  }

  function handleEdgeStart() {
    const src = props.source();
    if (src.covered || src.length <= 0) return;
    const cb = props.onEdgeStart ?? src.onPageStart;
    cb?.();
  }

  function handleEdgeEnd() {
    const src = props.source();
    if (src.covered || src.length <= 0) return;
    const cb = props.onEdgeEnd ?? src.onPageEnd;
    cb?.();
  }

  const threshold = props.edgeThreshold ?? 1;

  return (
    <List
      ref={(node: ListRef) => {
        listRef = node;
        lastRevealedFocus = -1;
        lastFocusId = undefined;
        revealFocusIfNeeded();
      }}
      testID={props.testID ?? "patina-virtual-guide"}
      each={listSource()}
      estimatedItemSize={pitch()}
      keyExtractor={(entry) => entry.key}
      scrollable={isScrollable()}
      loadMoreThreshold={threshold}
      loadMoreAtStartThreshold={threshold}
      onViewableItemsChange={handleViewableChange}
      onLoadMore={handleEdgeEnd}
      onLoadMoreAtStart={handleEdgeStart}
      empty={props.empty}
      style={props.style ?? { flex: 1, minHeight: 0 }}
    >
      {(entry, cellIndex) => {
        liveMounted += 1;
        cleanup(() => {
          liveMounted = Math.max(0, liveMounted - 1);
        });

        const current = computed<VirtualRow | undefined>(() => {
          const src = props.source();
          const idx = cellIndex();
          return idx >= 0 && idx < src.length ? src.at(idx) : undefined;
        });

        function offer(which: "select" | "menu"): Command | undefined {
          const src = props.source();
          if (src.covered) return undefined;
          const idx = cellIndex();
          if (idx < 0 || idx >= src.length) return undefined;
          return src.at(idx)[which];
        }

        const slot: VirtualRowSlot = Object.freeze({
          index: cellIndex,
          key: () => current()?.key ?? entry().key,
          channel: () => current()?.channel ?? "",
          title: () => current()?.title ?? "",
          timeSpan: () => current()?.timeSpan ?? "",
          focused: () => !!current()?.focused,
          playing: () => !!current()?.playing,
          live: () => !!current()?.live,
          nextTitle: () => current()?.nextTitle ?? "",
          covered,
          select: () => offer("select"),
          menu: () => offer("menu"),
          label: () => {
            const row = current();
            if (!row) return "";
            return [row.channel, row.title].filter(Boolean).join(" · ");
          },
        });

        const renderPresentation = props.renderRow ?? defaultRowPresentation;

        return (
          <View
            testID={"virtual-row-" + slot.key()}
            onWheel={props.onRowWheel ? (e: WheelEvent) => props.onRowWheel?.()?.(e) : undefined}
            style={{
              height: pitch(),
              paddingBottom: rowGap(),
              flexShrink: 0,
            }}
          >
            <View style={{ height: rowHeight(), flexShrink: 0 }}>
              <OfferButton
                command={slot.select}
                label={slot.label}
                testID="virtual-row-select"
              >
                {renderPresentation(slot)}
              </OfferButton>
            </View>
          </View>
        );
      }}
    </List>
  );
}
