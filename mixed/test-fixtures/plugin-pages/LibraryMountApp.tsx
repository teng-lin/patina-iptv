import "./desktop";
import { computed, mount, signal, Text, untracked, View } from "nsh";
import { browseView, detailView, libraryView } from "../../FullViews";
import type { RecordingsFrame, VodBrowseFrame, VodFrame } from "../../native";
import type { Hooks } from "../../PluginReload";
import { installScreens, screenSelection } from "../../ScreenSlot";
import type { Browse, Command, Detail, Recordings } from "../../ViewSDK";

type State = { covered: boolean; page: "browse" | "detail" | "recordings"; surface: number; mount: number; version: number;
  shows: boolean; open: boolean };
const state = signal<State>({ page: "browse", surface: 0, mount: 1, version: 1, shows: false, open: true, covered: false });
const change = (next: Partial<State>) => {
  const last = untracked(state);
  state.set({ ...last, version: last.version + 1, ...next });
};
const alive = signal(true);
const result = signal("none");
const note = signal("");
let mode = "mount";
// Where a mounted view fails on a frame after its first.
const broken = signal("");
let mounts = 0;
let hooked = "";
let read: (() => Browse | Detail | Recordings) | undefined;
let held: Command | undefined;

const button = (id: string, press: () => void) => (
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={press}><Text>{id}</Text></View>
);
const rows = (f: Browse | Detail | Recordings) =>
  f.kind === "recordings" ? f.items : f.page === "browse" ? f.cards : f.episodes;
const heading = (f: Browse | Detail | Recordings) => f.kind + " v" + ("status" in f ? f.status : "");
function snapshot(f: Browse | Detail | Recordings) {
  return <Text>{"Snapshot " + heading(f)}</Text>;
}
function mounted(reader: () => Browse | Detail | Recordings) {
  read = reader;
  if (mode === "decline") return null;
  if (mode === "throw") throw new Error("synthetic");
  const id = ++mounts;
  const local = signal(0);
  return <View>
    <Text>{() => "Mounted " + id + " " + heading(reader()) + " local " + local()}</Text>
    <Text>{() => { if (broken() === "text") throw new Error("synthetic"); return ""; }}</Text>
    {() => { if (broken() === "node") throw new Error("synthetic"); return null; }}
    {button("local", () => local.set(local() + 1))}
  </View>;
}
function install(hooks?: Hooks) {
  installScreens({ api: 5, views: { movies: snapshot, shows: snapshot, recordings: snapshot },
    mountedViews: { movies: mounted, shows: mounted, recordings: mounted } }, hooks);
}
install();

const blank = { focused: false };
function draw(s: State) {
  const send = (code: number) => result.set(s.version + ":" + code);
  const base = { surface: s.surface, mount: s.mount, version: s.version, isSeries: s.shows };
  if (s.page === "browse")
    return browseView({ ...base, status: "" + s.version, rail: { rows: [] }, tools: [], catalog: [{ ...blank, title: "Reef", action: 7 }] } as unknown as VodBrowseFrame, send);
  if (s.page === "detail")
    return detailView({ ...base, status: "" + s.version, actions: [], seasons: [], episodes: [{ title: "Part", select: s.covered ? 0 : 8, play: s.covered ? 0 : 9 }] } as unknown as VodFrame, send);
  return libraryView({ ...base, statusSummary: "" + s.version, actions: [], items: [{ title: "Bay", action: 6 }] } as unknown as RecordingsFrame, send);
}

// As nsh Renderer::render: one holder per key, whose content calls the renderer
// again with each value and disposes what the last call made.
function Host() {
  screenSelection();
  const key = computed(() => { const s = state(); return s.open ? [s.page, s.surface, s.mount].join(":") : ""; });
  return <Each of={key() ? [key()] : []} key={(k) => k}>
    {() => <View testID="placed" style={{ height: 200 }}>{() => draw(state())}</View>}
  </Each>;
}

mount(() => <View style={{ flex: 1 }}>
  {button("next", () => change({}))}
  {button("remount", () => change({ mount: untracked(state).mount + 1 }))}
  {button("peer", () => change({ surface: 1 }))}
  {button("shows", () => change({ shows: true }))}
  {button("detail", () => change({ page: "detail" }))}
  {button("recordings", () => change({ page: "recordings" }))}
  {button("close", () => change({ open: false }))}
  {button("open", () => change({ open: true }))}
  {button("cover", () => change({ covered: true }))}
  {button("uncover", () => change({ covered: false }))}
  {button("break-text", () => broken.set("text"))}
  {button("break-node", () => broken.set("node"))}
  {button("reinstall", () => install())}
  {button("uninstall", () => installScreens(null))}
  {button("decline", () => { mode = "decline"; install(); })}
  {button("throw", () => { mode = "throw"; install(); })}
  {button("reload", () => install({ drawn: () => { hooked += "drawn "; }, failed: () => { hooked += "failed "; } } as Hooks))}
  {button("reload-late", () => install({ drawn: () => { hooked += "drawn "; }, failed: () => { hooked += "failed "; broken.set(""); install(); } } as Hooks))}
  {button("reload-throw", () => { mode = "throw"; install({ drawn: () => { hooked += "drawn "; }, failed: () => { hooked += "failed "; mode = "mount"; install(); } } as Hooks); })}
  {button("hold", () => { held = rows(read!())[0]?.select; })}
  {button("replay", () => held?.())}
  {button("fresh", () => rows(read!())[0]?.select?.())}
  {button("note", () => note.set("hooks " + hooked + "mounts " + mounts))}
  {button("unmount", () => alive.set(false))}
  <Text>{() => "Result " + result()}</Text>
  <Text>{note}</Text>
  {() => alive() ? <Host /> : null}
</View>);
