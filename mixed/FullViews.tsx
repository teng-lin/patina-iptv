import { guideServices, type CatalogSources } from "./GuideServices";
import { wheelRows } from "./WheelRows";
import { computed, nativeModule, untracked, windowSize } from "nsh";
import { destinationItems, openPage } from "./Destinations";
import { action, fullView, mountedLibrary, palette, slotSender, guideBackdrop, guideCorner, guideMount, guideRail } from "./ScreenSlot";
import type { Browse, Command, Control, Detail, Guide, Recordings } from "./ViewSDK";
import type {
  GuideHeaderFrame,
  RailFrame,
  RailCommand,
  RecordingsFrame,
  VodBrowseFrame,
  VodFrame,
} from "./native";

const { NativeGuideLogo, NativeVodPoster } = nativeModule<typeof import("./native")>("patina/desktop");

type Send = (code: number) => void;

function controls(send: Send) {
  return (
    label: string,
    code: number,
    focused = false,
    selected = false,
    destructive = false,
  ): Control =>
    Object.freeze({
      label,
      run: action(send, code),
      focused,
      selected,
      destructive,
    });
}

/** `show` is missing for a page that is not mounted. */
function browseSnapshot(f: VodBrowseFrame, send: Send, show?: (first: number) => void): Browse {
  const kind = f.isSeries ? "shows" : "movies";
  const control = controls(send);
  return Object.freeze({
    kind,
    page: "browse",
    theme: palette,
    close: control(f.closeLabel, f.closeAction),
    tabs: Object.freeze(
      f.rail.rows
        .filter((row) => row.section)
        .map((row) =>
          Object.freeze({
            ...control(row.label, row.action, row.focused, row.selected),
            id: pageOf(f, row.action),
          }),
        ),
    ),
    tools: Object.freeze(
      f.tools.map((t) => control(t.label, t.action, t.focused)),
    ),
    category: control(f.text, f.action, f.categoryFocused),
    source: control(f.sourceLabel, f.sourceAction, f.sourceFocused),
    previousCategory: action(send, f.previousCategory),
    nextCategory: action(send, f.nextCategory),
    heroTitle: f.heroTitle,
    heroMetadata: f.heroMetadata,
    status: f.status,
    searchVisible: f.searchVisible,
    loading: f.loading,
    empty: f.empty,
    emptyText: f.emptyText,
    emptyAction: control(f.emptyLabel, f.emptyAction, f.emptyFocused),
    retry: control(f.retryLabel, f.retryAction, f.retryFocused),
    loadMore: control(f.loadMoreLabel, f.loadMoreAction),
    grid: show && f.grid?.columns ? browseGrid(f, send, show) : undefined,
    offset: f.catalogOffset,
    total: f.catalogTotal,
    columns: f.columns,
    hasMore: f.hasMore,
    previousPage: action(send, f.previousPage),
    nextPage: action(send, f.nextPage),
    cards: Object.freeze(
      f.catalog.map(
        ({
          title,
          isSeries,
          focused,
          completed,
          positionSecs,
          durationSecs,
          action: code,
        }) =>
          Object.freeze({
            title,
            isSeries,
            focused,
            completed,
            positionSecs,
            durationSecs,
            select: action(send, code),
          }),
      ),
    ),
  });
}

function pageOf(f: VodBrowseFrame, code: number) {
  const id = f.tabs.find((tab) => tab.action === code)?.id;
  return id === "vod-nav-movies" ? "movies" : id === "vod-nav-shows" ? "shows" : undefined;
}

function browseGrid(f: VodBrowseFrame, send: Send, show: (first: number) => void): Browse["grid"] {
  const { first, titles, columns, focus, groups } = f.grid;
  return Object.freeze({
    count: f.catalogTotal, columns, focus: focus ?? undefined, show,
    at: (place: number) => {
      const title = titles[place - first];
      if (!title) return undefined;
      const { action: code, ...card } = title.card;
      return Object.freeze({ ...card, select: action(send, code), note: title.note, poster: title.poster });
    },
    poster: (place: () => number, poster: () => number) => (
      <NativeVodPoster surface={f.surface} mount={f.mount} place={place()} poster={poster()} />
    ),
    categories: Object.freeze(groups.map((group) =>
      controls(send)(group.label, group.action, false, group.selected))),
  });
}

export function browseView(f: VodBrowseFrame, dispatch: Send, show: (first: number) => void) {
  const kind = f.isSeries ? "shows" : "movies";
  return mountedLibrary("browse", kind, f, (current) =>
    browseSnapshot(f, (code) => { if (current()) dispatch(code); }, show),
  ) ?? fullView(kind, (draw) => draw(browseSnapshot(f, slotSender(kind, dispatch))));
}

function detailSnapshot(f: VodFrame, send: Send): Detail {
  const kind = f.isSeries ? "shows" : "movies";
  const control = controls(send);
  return Object.freeze({
    kind,
    page: "detail",
    theme: palette,
    title: f.title,
    metadata: f.metadata,
    plot: f.plot,
    close: control("‹", f.back),
    status: f.status,
    statusKind: f.statusKind,
    focusArea: f.focusArea,
    completed: f.completed,
    positionSecs: f.positionSecs,
    durationSecs: f.durationSecs,
    actions: Object.freeze(
      f.actions.map((a) =>
        control(a.title, a.action, a.highlighted, a.selected),
      ),
    ),
    seasons: Object.freeze(
      f.seasons.map((s) =>
        control(s.title, s.action, s.highlighted, s.selected),
      ),
    ),
    previousSeason: action(send, f.previousSeason),
    nextSeason: action(send, f.nextSeason),
    previousPage: action(send, f.previousEpisodes),
    nextPage: action(send, f.nextEpisodes),
    episodes: Object.freeze(
      f.episodes.map((e) =>
        Object.freeze({
          ...control(e.title, e.play, e.highlighted, e.selected),
          select: action(send, e.select),
          completed: e.completed,
          positionSecs: e.positionSecs,
          durationSecs: e.durationSecs,
        }),
      ),
    ),
  });
}

export function detailView(f: VodFrame, dispatch: Send) {
  const kind = f.isSeries ? "shows" : "movies";
  return mountedLibrary("detail", kind, f, (current) =>
    detailSnapshot(f, (code) => { if (current()) dispatch(code); }),
  ) ?? fullView(kind, (draw) => draw(detailSnapshot(f, slotSender(kind, dispatch))));
}

function librarySnapshot(f: RecordingsFrame, send: Send): Recordings {
  const retired = f.retiredNotice;
  const control = controls(send);
  return Object.freeze({
    kind: "recordings",
    theme: palette,
    title: f.title,
    close: control(f.closeLabel, f.close),
    status: f.statusSummary,
    error: f.error,
    emptyMessage: f.emptyMessage,
    requirements: f.requirementsText,
    focusedTitle: f.focusedTitle,
    focusedStatus: f.focusedStatus,
    returnToPlayer: f.nowPlaying
      ? control(f.nowPlaying.returnLabel, f.nowPlaying.action)
      : undefined,
    notice: retired
      ? Object.freeze({
          title: retired.title,
          description: retired.description,
          lines: Object.freeze(retired.lines.split("\n")),
        })
      : undefined,
    actions: Object.freeze(
      f.actions.map((a) =>
        control(
          a.title,
          a.disabled ? 0 : a.action,
          a.selected,
          a.selected,
          a.destructive,
        ),
      ),
    ),
    offset: f.itemsOffset,
    total: f.total,
    active: f.active,
    previousPage: action(send, f.prevPage),
    nextPage: action(send, f.nextPage),
    items: Object.freeze(
      f.items.map(
        ({
          title,
          channelName,
          statusKind,
          statusLabel,
          dateLabel,
          timeSpan,
          durationSecs,
          capturedMib,
          reason,
          focused,
          busy,
          playing,
          action: code,
          optionsAction,
        }) =>
          Object.freeze({
            title,
            channelName,
            statusKind,
            statusLabel,
            dateLabel,
            timeSpan,
            durationSecs,
            capturedMib,
            reason,
            focused,
            busy,
            playing,
            select: action(send, code),
            options: action(send, optionsAction),
          }),
      ),
    ),
  });
}

export function libraryView(f: RecordingsFrame, dispatch: Send) {
  const kind = "recordings";
  return mountedLibrary("recordings", kind, f, (current) =>
    librarySnapshot(f, (code) => { if (current()) dispatch(code); }),
  ) ?? fullView(kind, (draw) => draw(librarySnapshot(f, slotSender(kind, dispatch))));
}

// A disposed accessor must never start reading another mount's frame.
const inert = controls(() => {})("", 0);
const retired: Guide = Object.freeze({
  kind: "guide", keys: false, theme: palette, time: "", rows: Object.freeze([]),
  next: Object.freeze({ title: "", timeSpan: "" }),
  channel: "", title: "", description: "", timeSpan: "", source: "", emptyMessage: "",
  emptyAction: inert, menu: inert, now: inert, groups: inert,
  state: "empty", covered: true, columnsOpen: false, columnsWidth: 0,
  preview: Object.freeze({ x: 0, y: 0, width: 0, height: 0, playing: false, focused: false }),
});

// The one command that may outlive an offer: open TV Guide, or leave it.
// Native grants it with full.pageVersion, which it accepts for this action
// only. The grant is taken once and never renewed: any change of window, mount,
// registration, rail grant, direction or pageVersion issues a new command, and
// the old one stays dead. Rows, menus and every other command keep their stamps.
const PAGE_ACTION = 2147483647;
// This and more ask for the rows from that place on (`Guide.list`).
const ROWS_FROM = PAGE_ACTION + 1;
// Native knows a row's logo by its index among all rows of the frame.
const frameRows = new WeakMap<Guide, readonly Guide["rows"][number][]>();
const unavailable: Command = () => {};
function pageRoute(
  frame: () => GuideHeaderFrame | undefined,
  dispatch: (frame: GuideHeaderFrame, action: number) => void,
  rail: (() => RailFrame) | undefined,
  current: () => boolean,
) {
  // A frame arrives only while this mount owns a visible, active page.
  const route = computed(() => {
    const f = frame(), g = f?.full, r = rail?.();
    if (!f || !g?.pageVersion || g.covered || g.columnsOpen || !g.switchPage) return "";
    if (!r?.canNavigate || !r.mount || r.surface !== f.surface || r.destination) return "";
    return [f.surface, f.mount, r.mount, g.timeline ? "home" : "guide", g.pageVersion].join("/");
  });
  const lease = computed<Command | undefined>(() => {
    if (!route()) return undefined;
    const version = untracked(frame)!.full.pageVersion!;
    const command = () => {
      if (!current() || untracked(lease) !== command) return;
      const f = untracked(frame);
      if (f) dispatch({ ...f, version }, PAGE_ACTION);
    };
    return command;
  });
  // Refused by native or by a guard above, the route does nothing. It must not
  // fall through to the strict offer. Only an older host, which knows no
  // pageVersion, has no route at all.
  return () => lease() ?? (frame()?.full?.pageVersion === undefined ? undefined : unavailable);
}

export function liveView(
  frame: () => GuideHeaderFrame | undefined,
  dispatch: (frame: GuideHeaderFrame, action: number) => void,
  rail?: () => RailFrame,
  press?: (command: RailCommand) => void,
  sources?: CatalogSources,
) {
  return fullView("guide", (draw) => {
    const mount = guideMount();
    if (mount) {
      // Keep cleanup on the slot owner. A held command must still own the
      // projection that offered it, even before a lazy memo has been read.
      // One renderer per lease. Resolve the current immutable row by reference.
      // Neither a rowKey nor a previous projection can authorize a logo.
      const { surface, mount: binding } = untracked(frame) ?? {};
      // Check the binding once for the whole window. Individual logos still
      // require the exact row object from this projection.
      const bound = computed(() => {
        const f = frame();
        return !!f && f.surface === surface && f.mount === binding;
      });
      const mountedLogo: Guide["mountedLogo"] = NativeGuideLogo ? row => {
        // Keep the row position separate from the version. A fresh projection
        // must refresh the native stamp even when the row stays in one slot.
        const index = computed(() => {
          if (!mount.current() || !bound()) return -1;
          const item = row();
          return item?.logo ? (frameRows.get(projection())?.indexOf(item) ?? -1) : -1;
        });
        const valid = computed(() => index() >= 0);
        return (
          <NativeGuideLogo
            surface={valid() ? surface ?? 0 : 0}
            mount={valid() ? binding ?? 0 : 0}
            version={valid() ? frame()?.version ?? 0 : 0}
            index={Math.max(0, index())}
          />
        );
      } : undefined;
      const services = guideServices(sources, mount.catalogs, frame, mount.current);
      const route = pageRoute(frame, dispatch, rail, mount.current);
      const projection = computed<Guide>(() => {
        const f = frame();
        if (!f) return retired;
        const current = () => mount.current() && !snapshot.covered && untracked(projection) === snapshot;
        const snapshot: Guide = guideSnapshot(f, action => {
          if (current()) dispatch(f, action);
        }, rail?.(), press && (command => { if (current()) press(command); }), mountedLogo, route(), services(), (id, from) => { if (current()) openPage(id, from); }, first => {
          // Reads only, so a newer frame of this mount may carry it.
          const now = mount.current() ? untracked(frame) : undefined;
          if (now?.mount === f.mount && now.full.windowVersion)
            dispatch({ ...now, version: now.full.windowVersion }, ROWS_FROM + first);
        });
        return snapshot;
      });
      const read = () => mount.current() ? projection() : retired;
      // A synchronous initial read must not subscribe the outer slot.
      try {
        const content = untracked(() => mount.draw(read));
        if (content) return content;
      } catch {
        mount.fail();
      }
      mount.retire();
    }
    const f = frame();
    if (!f) return null;
    const send = slotSender("guide", action => dispatch(f, action));
    const r = rail?.();
    const navigate = r && press ? slotSender("guide", action => press({
      surface: r.surface, mount: r.mount, version: r.version, action,
    })) : undefined;
    return draw(guideSnapshot(f, send, r, navigate && (command => navigate(command.action))));
  });
}

function guideSnapshot(
  f: GuideHeaderFrame, send: Send, rail?: RailFrame, press?: (command: RailCommand) => void,
  mountedLogo?: Guide["mountedLogo"],
  route?: Command,
  services?: Guide["services"],
  page: typeof openPage = openPage,
  show?: (first: number) => void,
): Guide {
  const g = f.full;
  // Never derive identity from display text, actions or array position.
  // Reject every occurrence of an ambiguous token, including the first.
  const keys = new Map<string, number>();
  if (f.visible && g.active && !g.covered) {
    for (const { rowKey } of f.lineup) {
      if (typeof rowKey === "string" && rowKey.trim())
        keys.set(rowKey, (keys.get(rowKey) ?? 0) + 1);
    }
  }
  const backdrop = guideBackdrop();
  const plane = backdrop && !guideCorner() ? windowSize() : undefined;
  const control = controls(send);
  // Rail action zero is valid. Keep its own mount and revision, and also
  // retire these shortcuts when the rendering guide slot goes away.
  const navigate = rail && press && rail.canNavigate && rail.mount &&
    rail.surface === f.surface && !rail.destination && !g.covered
      ? (action: number) => press({
          surface: rail.surface, mount: rail.mount, version: rail.version, action,
        })
      : undefined;
  // The panel's page rows, last so that a focus index still names its section.
  const pages = navigate && rail && guideRail() ? destinationItems(rail.surface) : [];
  const rows = guideRows(f, send, keys);
  // An older Patina sends only the rows around the focus.
  const places = g.rowPlaces;
  const beside = places ? rows.slice(0, g.rowsBeside) : rows;
  const placed = places && new Map(places.map((place, i) => [place, rows[i]]));
  const guide: Guide = Object.freeze({
        kind: "guide",
        mountedLogo, services,
        list: placed && show && g.windowVersion ? Object.freeze({
          count: g.rowCount, focus: g.rowFocus, show,
          at: (place: number) => placed.get(place),
        }) : undefined,
        compact: g.timeline,
        toggleLayout: g.covered ? undefined : action(send, g.switchPage),
        navigation: navigate && rail ? Object.freeze(rail.rows.map(
          ({ label, icon, selected, bottom, action }) =>
            Object.freeze({ label, icon, selected, bottom, run: () => navigate(action) }),
        ).concat(pages.map(({ id, label, icon }) =>
          Object.freeze({ label, icon, selected: false, bottom: false, run: () => page(id, rail) }),
        ))) : undefined,
        theme: palette,
        keys: f.lineupKeys,
        time: f.lineupTime || f.rulerDateTime,
        channel: f.channelName,
        title: f.programTitle,
        description: f.description,
        timeSpan: f.timeSpan,
        source: f.sourceLabel,
        emptyMessage: f.emptyMessage,
        emptyAction: control(
          f.emptyActionLabel,
          f.emptyAction,
          f.emptyActionFocused,
        ),
        menu: control(f.menuLabel, f.openMenu),
        now: control(f.rulerNowLabel, f.rulerNow),
        groups: control(g.listName, g.openGroups),
        timeline: g.timeline,
        switchPage: action(send, g.switchPage),
        pageRoute: route,
        home: action(send, g.home),
        addPlaylist: g.addPlaylist ? control(g.addLabel, g.addPlaylist, g.addFocused) : undefined,
        destinationFocus: g.destinationFocus || undefined,
        listFocus: g.listFocus,
        favorite: f.favorite,
        favorites: g.favoritesLabel
          ? control(g.favoritesLabel, g.openFavorites, false, !g.openFavorites)
          : undefined,
        allChannels: g.allLabel
          ? control(g.allLabel, g.openAll, false, !g.openAll)
          : undefined,
        state: g.state,
        covered: g.covered,
        columnsOpen: g.columnsOpen,
        columnsWidth: backdrop ? 0 : g.columnsWidth,
        preview: Object.freeze({
          x: plane ? 0 : g.previewX,
          y: plane ? 0 : g.previewY,
          width: plane?.width ?? g.previewWidth,
          height: plane?.height ?? g.previewHeight,
          playing: g.playing,
          focused: g.previewFocused,
          open: action(send, g.openPlayer),
        }),
        openRail: action(send, g.openRail),
        closeColumns: action(send, g.closeColumns),
        rowUp: action(send, g.rowUp),
        rowDown: action(send, g.rowDown),
        wheelRows: wheelRows(g, send),
        rowsUp: action(send, g.rowsUp),
        rowsDown: action(send, g.rowsDown),
        earlier: action(send, g.earlier),
        later: action(send, g.later),
        next: Object.freeze({
          title: f.lineupNext.title,
          timeSpan: f.lineupNext.timeSpan,
        }),
        rows: Object.freeze(beside),
  });
  frameRows.set(guide, rows);
  return guide;
}

function guideRows(f: GuideHeaderFrame, send: Send, keys: ReadonlyMap<string, number>): Guide["rows"][number][] {
  return f.lineup.map(
    ({
      rowKey,
      playing,
      startOffsetMinutes,
      endOffsetMinutes,
      channel,
      title,
      timeSpan,
      state,
      live,
      focused,
      next,
      airings,
      select,
      menu,
    }, index) =>
      Object.freeze({
        rowKey: state !== "unavailable" && rowKey && keys.get(rowKey) === 1 ? rowKey : undefined,
        playing,
        logo: state === "unavailable" || !NativeGuideLogo ? undefined : () => (
          <NativeGuideLogo surface={f.surface} mount={f.mount} version={f.version} index={index} />
        ),
        startOffsetMinutes: startOffsetMinutes ?? undefined,
        endOffsetMinutes: endOffsetMinutes ?? undefined,
        channel,
        title,
        timeSpan,
        state,
        live,
        focused,
        favorite: focused && f.favorite,
        airings: Object.freeze(airings.map(airing => Object.freeze({
          startOffsetMinutes: airing.startOffsetMinutes ?? undefined,
          endOffsetMinutes: airing.endOffsetMinutes ?? undefined,
          title: airing.title,
          timeSpan: airing.timeSpan,
        }))),
        select: action(send, select),
        menu: action(send, menu),
        next: Object.freeze({
          startOffsetMinutes: next.startOffsetMinutes ?? undefined,
          endOffsetMinutes: next.endOffsetMinutes ?? undefined,
          title: next.title,
          timeSpan: next.timeSpan,
        }),
      }),
          );
}
