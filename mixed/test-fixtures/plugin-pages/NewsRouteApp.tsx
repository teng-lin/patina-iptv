// Only opened by news-route.test.tsx. A stand-in for the native guide that
// follows the same rules: rows only for a full guide or for News while it holds
// a ticket, a new version for each change, and no command from an old one.
import { rail } from "./desktop";
import { computed, mount, Overlay, signal, Text, untracked, View } from "nsh";
import type { DestinationFrame } from "../../DestinationSDK";
import { liveView } from "../../FullViews";
import type { GuideHeaderCommand, GuideHeaderFrame } from "../../native";
import { withNews } from "../../NewsRoute";
import { newsEnabled, restoreNews, setNews } from "../../NewsSetting";
import { DesktopRail } from "../../Rail";
import { installScreens, screenSelection } from "../../ScreenSlot";
import { cinema, uhf } from "./newsGuides";

const top = signal(0);
const covered = signal(false);
const empty = signal(false);
const sent = signal("none");
const paged = signal(0);
// A computed value runs once before the shell is mounted.
const selection = signal<() => string>(() => "");
const asks = (name: string) => withNews(selection()()).split(",").includes(name);
const next = { title: "", timeSpan: "", startOffsetMinutes: null, endOffsetMinutes: null };
const MENU = 100, DOWN = 200, UP = 201, EMPTY = 202;

let version = 0;
const guide = computed<GuideHeaderFrame>(() => {
  const active = asks("full-guide") || (asks("news-rows") && rail().destination !== 0);
  const open = active && !covered();
  const first = top();
  const none = empty();
  return {
    surface: 0, mount: 1, version: ++version, visible: true, accentColor: "", rulerDateColor: "", gameTitle: "",
    gameNotice: "", channelName: "", favorite: false, programTitle: "", sourceLabel: "", timeSpan: "", timeLeft: "",
    live: false, progressPct: 0, description: "", menuLabel: "", openMenu: 0, programTarget: 0, rulerDateTime: "20:00",
    rulerNowLabel: "", rulerNow: 0, empty: none, emptyMessage: none ? "No channels" : "", emptyActionId: "",
    emptyActionLabel: none ? "Add a playlist" : "", emptyActionFocused: false, emptyAction: none && open ? EMPTY : 0,
    lineupKeys: false, lineupTime: "20:00", lineupNext: next,
    lineup: !active || none ? [] : [0, 1, 2].map((i) => ({
      rowKey: "row-" + (first + i), channel: "Station " + (first + i), title: "Bulletin", timeSpan: "20:00 – 21:00",
      state: "title", live: true, playing: false, focused: i === 0, startOffsetMinutes: 0, endOffsetMinutes: 60, next,
      select: open ? 1 + i : 0, menu: open ? MENU + i : 0,
    })),
    full: {
      active, state: active ? (none ? "empty" : "ready") : "", covered: covered(), listName: "All channels",
      previewX: 0, previewY: 0, previewWidth: 320, previewHeight: 180, playing: false, previewFocused: false,
      columnsOpen: true, columnsWidth: 200, openPlayer: 0, openGroups: 0, favoritesLabel: "", openFavorites: 0,
      timeline: false, switchPage: 0, pageVersion: 0, home: 0, addPlaylist: 0, addLabel: "", addFocused: false,
      destinationFocus: 0, listFocus: false, allLabel: "", openAll: 0, openRail: 0, closeColumns: 0, remote: false, leaveControls: 0, atRoot: 0, notAtRoot: 0,
      controlsActive: false, controlEntry: 0, controlKeys: "",
      rowUp: 0, rowDown: 0, wheelRows: [], rowsUp: open && first ? UP : 0, rowsDown: open && !none ? DOWN : 0,
      earlier: 0, later: 0,
    },
  };
});
Object.assign((globalThis as any).patinaDesktop.GuideHeaderPilot, {
  send(command: GuideHeaderCommand) {
    const now = untracked(guide);
    if (command.version !== now.version || !now.full.active || now.full.covered) return void sent.set("refused");
    if (command.action === DOWN) top.set(top() + 3);
    else if (command.action === UP) top.set(top() - 3);
    if (command.action === DOWN || command.action === UP) paged.set(paged() + 1);
    sent.set(command.action === EMPTY ? "empty" : command.action >= DOWN ? "page" :
      command.action >= MENU ? "menu " + (top() + command.action - MENU) : "watch " + (top() + command.action - 1));
  },
});

const foreign = ({ open }: DestinationFrame) => (
  <View testID="foreign-open" onPress={() => sent.set(open!("news") ? "opened" : "not opened")}><Text>Foreign page</Text></View>
);
const guides: Record<string, unknown> = {
  builtin: { api: 0 }, cinema, uhf,
  bad: { ...(cinema as object), extensionTheme: { accent: "red" } },
  own: { api: 5, channelDestinations: { news: { id: "news", title: "Own", source: "channels", items: [], render: foreign } } },
  foreign: { api: 5, channelDestinations: { page: { id: "page", title: "Page", source: "channels", items: [], render: foreign } } },
};
const button = (id: string, press: () => void) => (
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={press} style={{ width: 90, height: 24 }}><Text>{id}</Text></View>
);
mount(() => {
  const selected = screenSelection();
  selection.set(selected);
  return (
    // A key, because a pointer press would move the focus under test.
    <View style={{ flex: 1 }} onKeyDown={(e) => { if (e.key === "a") top.set(top() + 1); }}>
      <View style={{ height: 160 }}><DesktopRail frame={rail} selection={selected} guide={guide} /></View>
      <View style={{ height: 200 }}>{() => (guide().full.active
        ? liveView(() => (guide().full.active ? guide() : undefined), () => {}, rail) : null)
        ?? <Text testID="stock-guide">Built-in guide</Text>}</View>
      <Text testID="sent">{() => "Sent " + sent()}</Text>
      <Text testID="paged">{() => "Paged " + paged()}</Text>
      <Text testID="asked">{() => "Asked " + (asks("news-rows") ? "rows" : "nothing")}</Text>
      <Text testID="catalog">{() => (asks("channel-catalog") || asks("media-catalog") ? "Catalog" : "No catalog")}</Text>
      <Text testID="selection">{() => "Selected " + selected()}</Text>
      <Text testID="choice">{() => (newsEnabled() ? "News on" : "News off")}</Text>
      {/* Drawn again above each page, as a remote or Settings acts whatever is open. */}
      {() => (rail().destination, asks("news-rows"), <Overlay anchor={{ x: 0, y: 800 }} placement="bottom" align="start" style={{ width: 1000, height: 60, flexDirection: "row", flexWrap: "wrap" }}>
        {Object.keys(guides).map((id) => button("use-" + id, () => installScreens(guides[id], { drawn() {}, failed() { sent.set("rolled back"); } })))}
        {button("news-on", () => void setNews(true))}
        {button("news-off", () => void setNews(false))}
        {button("offer", () => void restoreNews())}
        {button("choose-while-restoring", () => { void restoreNews(); void setNews(true); })}
        {button("escape", () => rail.set({ ...rail(), destination: 0 }))}
        {button("cover", () => covered.set(!covered()))}
        {button("empty", () => empty.set(!empty()))}
        {button("peer", () => rail.set({ ...rail(), surface: rail().surface ? 0 : 1 }))}
      </Overlay>)}
    </View>
  );
});
