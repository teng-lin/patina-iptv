import { action, fullView, palette, slotSender } from "./ScreenSlot";
import type { Control } from "./ViewSDK";
import type {
  GuideHeaderFrame,
  RecordingsFrame,
  VodBrowseFrame,
  VodFrame,
} from "./native";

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

export function browseView(f: VodBrowseFrame, dispatch: Send) {
  const kind = f.isSeries ? "shows" : "movies";
  const send = slotSender(kind, dispatch);
  const control = controls(send);
  return fullView(kind, (draw) =>
    draw(
      Object.freeze({
        kind,
        page: "browse",
        theme: palette,
        close: control(f.closeLabel, f.closeAction),
        tabs: Object.freeze(
          f.tabs.map((t) => control(t.label, t.action, t.focused, t.selected)),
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
      }),
    ),
  );
}

export function detailView(f: VodFrame, dispatch: Send) {
  const kind = f.isSeries ? "shows" : "movies";
  const send = slotSender(kind, dispatch);
  const control = controls(send);
  return fullView(kind, (draw) =>
    draw(
      Object.freeze({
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
      }),
    ),
  );
}

export function libraryView(f: RecordingsFrame, dispatch: Send) {
  const send = slotSender("recordings", dispatch);
  const control = controls(send);
  const retired = f.retiredNotice;
  return fullView("recordings", (draw) =>
    draw(
      Object.freeze({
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
      }),
    ),
  );
}

export function liveView(f: GuideHeaderFrame, dispatch: Send) {
  const send = slotSender("guide", dispatch);
  const g = f.full;
  const control = controls(send);
  return fullView("guide", (draw) =>
    draw(
      Object.freeze({
        kind: "guide",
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
        state: g.state,
        covered: g.covered,
        columnsOpen: g.columnsOpen,
        columnsWidth: g.columnsWidth,
        preview: Object.freeze({
          x: g.previewX,
          y: g.previewY,
          width: g.previewWidth,
          height: g.previewHeight,
          playing: g.playing,
          focused: g.previewFocused,
          open: action(send, g.openPlayer),
        }),
        openRail: action(send, g.openRail),
        closeColumns: action(send, g.closeColumns),
        rowsUp: action(send, g.rowsUp),
        rowsDown: action(send, g.rowsDown),
        earlier: action(send, g.earlier),
        later: action(send, g.later),
        next: Object.freeze({
          title: f.lineupNext.title,
          timeSpan: f.lineupNext.timeSpan,
        }),
        rows: Object.freeze(
          f.lineup.map(
            ({
              channel,
              title,
              timeSpan,
              state,
              live,
              focused,
              next,
              select,
              menu,
            }) =>
              Object.freeze({
                channel,
                title,
                timeSpan,
                state,
                live,
                focused,
                select: action(send, select),
                menu: action(send, menu),
                next: Object.freeze({
                  title: next.title,
                  timeSpan: next.timeSpan,
                }),
              }),
          ),
        ),
      }),
    ),
  );
}
