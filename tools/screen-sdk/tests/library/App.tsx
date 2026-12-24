import { cleanup, mount, signal, Text, untracked, View } from "nsh";
import { createLibrary, OfferButton, type Browse, type Command, type Detail, type Recordings } from "patina-sdk";

type Screen = Browse | Detail | Recordings;
const CARDS = 24;
const theme = { accent: "#a7d8ff", background: "#172331", text: "#ffffff", muted: "#aaaaaa" };
const result = signal("none");
const control = (label: string, focused = false, run?: Command) =>
  ({ label, run, focused, selected: false, destructive: false });
let serial = 0;

// Generated data only. Every offer has new commands, as the host's do.
function browse(focus: number, over: Partial<Browse> = {}, retitle = -1, count = CARDS): Browse {
  const offer = ++serial;
  return {
    kind: "movies", page: "browse", theme, offset: 0, total: count, columns: 6, hasMore: false,
    close: control("Close"), tabs: [], tools: [], source: control(""), category: control("All"),
    heroTitle: "Shelf", heroMetadata: "", status: "", searchVisible: false, loading: false,
    empty: false, emptyText: "", emptyAction: control(""), retry: control(""), loadMore: control(""),
    cards: Array.from({ length: count }, (_, i) => ({
      title: i === retitle ? "Renamed " + i : "Film " + i, isSeries: false, focused: i === focus,
      completed: false, positionSecs: 0, durationSecs: 60,
      select: () => result.set(offer + ":" + i),
    })),
    ...over,
  };
}
function recordings(busy: boolean): Recordings {
  const offer = ++serial;
  return {
    kind: "recordings", theme, title: "Recorded", offset: 0, total: 1, active: 0, close: control("Close"),
    status: "", error: busy ? "Disk low" : "", emptyMessage: "", requirements: "", focusedTitle: "",
    focusedStatus: "", actions: [control("Delete", false, () => result.set(offer + ":delete"))],
    items: [{
      title: "Harbor", channelName: "Bay", statusKind: "saved", statusLabel: busy ? "Working" : "Saved",
      dateLabel: "", timeSpan: "", durationSecs: 60, capturedMib: 1, reason: "", focused: true, busy,
      playing: false, select: () => result.set(offer + ":0"), options: () => result.set(offer + ":options"),
    }],
  } as unknown as Recordings;
}
function detail(focus: number): Detail {
  const offer = ++serial;
  return {
    kind: "shows", page: "detail", theme, title: "Tides", metadata: "", plot: "", close: control("Back"),
    actions: [{ ...control("Play"), run: () => result.set(offer + ":play") }], status: "", statusKind: "",
    focusArea: "", completed: false, seasons: [],
    episodes: [0, 1].map(i => ({ ...control("Part " + i, i === focus, () => result.set(offer + ":run" + i)),
      select: () => result.set(offer + ":" + i), completed: i === 0, positionSecs: 5, durationSecs: 60 })),
  };
}

const first = browse(0);
const frame = signal<Screen>(first);
const alive = signal(true);
const report = signal("");
const runs = { title: 0, focus: 0, head: 0, mounts: 0 };
let held: Command | undefined;
let heldTitle: (() => string) | undefined;

function Shelf() {
  const library = createLibrary(frame);
  heldTitle = library.row(0).title;
  runs.mounts++;
  cleanup(() => { runs.mounts += 100; });
  return <View style={{ flex: 1 }}>
    <Text>{() => { runs.head++; return "Head " + library.title() + " " + library.count() + " " + library.error(); }}</Text>
    <Text>{() => "Focus " + library.focusIndex() + " " + library.page()}</Text>
    {Array.from({ length: CARDS }, (_, i) => {
      const card = library.row(i);
      return <View style={{ height: 18, backgroundColor: (runs.focus++, card.focused() ? "#ffffff" : "#222222") }}>
        <OfferButton testID={"card-" + i} label={card.title} command={card.select} selected={card.focused}>
          <Text>{() => { runs.title++; return card.title() + (card.busy() ? " busy" : "") + (card.status() && " " + card.status()); }}</Text>
        </OfferButton>
      </View>;
    })}
    <View testID="hold" onPress={() => { held = library.row(0).select(); }}><Text>hold</Text></View>
    <View testID="hold-play" onPress={() => { held = library.row(1).play(); }}><Text>hold play</Text></View>
    <View testID="hold-action" onPress={() => { held = library.action(0); }}><Text>hold action</Text></View>
    <View testID="hold-options" onPress={() => { held = library.row(0).options(); }}><Text>hold options</Text></View>
  </View>;
}

const step = (id: string, run: () => void) =>
  <View testID={id} onPress={run}><Text>{id}</Text></View>;
mount(() => <View style={{ flex: 1 }}>
  <View style={{ flexDirection: "row", gap: 8 }}>
    {step("focus-next", () => {
      const screen = untracked(frame) as Browse;
      frame.set(browse(screen.cards.findIndex(c => c.focused) + 1));
    })}
    {step("same", () => frame.set(browse(0)))}
    {step("rename", () => frame.set(browse(0, {}, 3)))}
    {step("shrink", () => frame.set(browse(0, {}, -1, 2)))}
    {step("empty", () => frame.set(browse(-1, { empty: true }, -1, 0)))}
    {step("first", () => frame.set(first))}
    {step("detail", () => frame.set(detail(1)))}
    {step("recordings", () => frame.set(recordings(false)))}
    {step("busy", () => frame.set(recordings(true)))}
    {step("unmount", () => alive.set(false))}
    {step("replay", () => held?.())}
    {step("zero", () => { runs.title = runs.focus = runs.head = 0; report.set("zeroed"); })}
    {step("report", () => report.set(`titles ${runs.title} focus ${runs.focus} head ${runs.head} mounts ${runs.mounts}`))}
    {step("read-held", () => report.set("held [" + heldTitle?.() + "]"))}
  </View>
  <Text>{() => "Result " + result()}</Text>
  <Text testID="report">{report}</Text>
  {() => alive() ? <Shelf /> : null}
</View>);
