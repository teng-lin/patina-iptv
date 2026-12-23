import { mount, signal, Text, View, type JSX } from "nsh";
import * as Plugin from "./Plugin";
import type { Browse, Command, Control, Detail, Guide, Recordings, Views } from "./ViewSDK";

// Synthetic host. It plays the part of Patina's snapshots and records every
// command the design dispatches. It never tunes, stores or requests anything.
const views: Views = (Plugin as { views?: Views }).views ?? {};
const mounted = (Plugin as { mountedGuide?: (read: () => Guide) => JSX.Element | null }).mountedGuide;
console.log("patina-journey-views " + Object.keys(views).sort().join(","));

const journal = signal<readonly string[]>([]);
const theme = { accent: "#a7d8ff", background: "#172331", text: "#ffffff", muted: "#b0b8c0" };

// Commands belong to one frame. A design that keeps one past its frame is
// recorded as STALE, which no journey accepts.
let current = 0;
function frameOf<T>(build: (did: (name: string) => Command) => T): () => T {
  return () => {
    const own = ++current;
    return build((name) => () => journal.set([...journal(), own === current ? name : "STALE " + name]));
  };
}
const control = (label: string, run?: Command, more: Partial<Control> = {}): Control =>
  ({ label, run, focused: false, selected: false, destructive: false, ...more });

const CHANNELS = ["Amber", "Birch", "Cobalt", "Dune", "Ember", "Fjord", "Grove", "Haven", "Islet"];
function guide(focus: number, playing: number, later = false) {
  return frameOf((did): Guide => {
    const span = later ? "20:00–21:00" : "19:00–20:00";
    const rows = CHANNELS.map((name, i) => ({
      channel: name + " One", title: (later ? "Night Match " : "Early Report ") + (i + 1), timeSpan: span, state: "title",
      live: !later, focused: i === focus, playing: i === playing,
      startOffsetMinutes: 0, endOffsetMinutes: 60,
      next: { title: "After " + (i + 1), timeSpan: later ? "21:00–22:00" : "20:00–21:00", startOffsetMinutes: 60, endOffsetMinutes: 120 },
      select: did("select " + (i + 1)), menu: did("menu " + (i + 1)),
    }));
    const row = rows[focus];
    return {
      kind: "guide", theme, time: later ? "20:00" : "19:15", keys: true, rows, next: row.next,
      channel: row.channel, title: row.title, timeSpan: row.timeSpan, description: "Generated description.", source: "",
      emptyMessage: "", emptyAction: control(""), menu: control("Menu", did("menu")),
      now: control("Return", later ? did("now") : undefined), groups: control("Groups", did("groups")),
      state: "ready", covered: false, columnsOpen: false, columnsWidth: 0,
      preview: { x: 0, y: 0, width: 0, height: 0, playing: true, focused: false },
      rowUp: did("rowUp"), rowDown: did("rowDown"), earlier: did("earlier"), later: did("later"),
    };
  });
}

function show(season: 1 | 2) {
  return frameOf((did): Detail => ({
    kind: "shows", page: "detail", theme, title: "Generated Voyage", metadata: "2 seasons", plot: "", close: control("Close", did("close")),
    actions: [], status: "", statusKind: "", focusArea: "episodes", completed: false,
    seasons: [1, 2].map((n) => control("Season " + n, did("season " + n), { selected: n === season })),
    // The third episode has the same name in both seasons.
    episodes: [season === 1 ? "1. Harbor Lights" : "1. Second Dawn", "2. Middle Water", "3. The Crossing"].map((label, i) => ({
      ...control(label, did(`play S${season}E${i + 1}`), { focused: i === 0 }), select: undefined,
      completed: false, positionSecs: i === 2 ? 17 * 60 : null, durationSecs: 2700,
    })),
  }));
}

const film = frameOf((did): Detail => ({
  kind: "movies", page: "detail", theme, title: "Generated Aurora", metadata: "2021", plot: "", close: control("Close", did("close")),
  actions: [control("Resume", did("resume"), { focused: true }), control("Play from beginning", did("restart"))],
  status: "", statusKind: "", focusArea: "actions", completed: false, positionSecs: 2280, durationSecs: 6000, seasons: [], episodes: [],
}));

const comedies = frameOf((did): Browse => ({
  kind: "movies", page: "browse", theme, columns: 3, hasMore: false, offset: 0, total: 6,
  cards: ["Quince", "Rhubarb", "Saffron", "Tamarind", "Umbra", "Vetiver"].map((title, i) => ({
    title, isSeries: false, focused: i === 0, completed: false, select: did("open " + title),
  })),
  close: control("Close", did("close")), tabs: [], tools: [], source: control("All playlists", did("source")),
  category: control("Family comedy", did("category")), heroTitle: "Quince", heroMetadata: "Film", status: "",
  searchVisible: false, loading: false, empty: false, emptyText: "", emptyAction: control(""), retry: control(""), loadMore: control(""),
}));

const recordings = frameOf((did): Recordings => ({
  kind: "recordings", theme, active: 0, offset: 0, total: 2, title: "Recordings", close: control("Close", did("close")),
  items: ["22:00–22:30", "18:00–18:30"].map((timeSpan, i) => ({
    title: "Generated Evening News", channelName: "Amber One", statusKind: "completed", statusLabel: "Saved", dateLabel: "Yesterday",
    timeSpan, durationSecs: 1800, capturedMib: 200, reason: "", focused: i === 1, busy: false, playing: false,
    select: did("play " + timeSpan.slice(0, 5)), options: did("options " + timeSpan.slice(0, 5)),
  })),
  status: "", error: "", emptyMessage: "", requirements: "", focusedTitle: "", focusedStatus: "", actions: [],
}));

type Scene = { surface: keyof Views; build: () => Guide | Browse | Detail | Recordings };
const scenes: Record<string, Scene> = {
  ...Object.fromEntries(CHANNELS.map((_, i) => ["focus-" + i, { surface: "guide", build: guide(i, 0) }])),
  "none-playing": { surface: "guide", build: guide(5, -1) },
  "later-3": { surface: "guide", build: guide(3, 0, true) },
  "season-1": { surface: "shows", build: show(1) }, "season-2": { surface: "shows", build: show(2) },
  film: { surface: "movies", build: film }, comedies: { surface: "movies", build: comedies },
  recordings: { surface: "recordings", build: recordings },
} as Record<string, Scene>;

const scene = signal<{ surface: keyof Views; frame: ReturnType<Scene["build"]> } | null>(null);
const show_ = (name: string) => {
  const next = scenes[name];
  scene.set({ surface: next.surface, frame: next.build() });
};

function draw(surface: keyof Views): JSX.Element {
  // Same preference as the real host: one mounted guide, otherwise a snapshot per frame.
  if (surface === "guide" && mounted) return mounted(() => scene()!.frame as Guide);
  return () => {
    const render = views[surface] as ((frame: unknown) => JSX.Element | null) | undefined;
    const now = scene();
    return render && now?.surface === surface ? render(now.frame) : null;
  };
}

function Journeys() {
  return (
    <View style={{ flex: 1 }}>
      <View testID="design" style={{ flex: 1 }}>
        <Each of={scene() ? [scene()!.surface] : []}>{(surface) => draw(surface())}</Each>
      </View>
      <View style={{ position: "absolute", top: 0, left: 0, height: 3, flexDirection: "row" }}>
        {Object.keys(scenes).map((name) => <View testID={"scene-" + name} onPress={() => show_(name)} style={{ width: 3, height: 3 }} />)}
      </View>
      <Text testID="journal" style={{ position: "absolute", bottom: 0, left: 0, fontSize: 1, opacity: 0 }}>{"journal:" + journal().join("|")}</Text>
    </View>
  );
}
mount(Journeys);
