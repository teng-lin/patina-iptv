import { computed, host, mount, signal, Text, View } from "nsh";
import { createGuideInput, createGuideWindow, GuideMoveButton, VirtualGuide, type Guide, type GuideMove, type VirtualGuideHandle } from "patina-sdk";

// A synthetic host with the native rules: nine positions around the cursor,
// one stamp per frame, stale stamps refused, restricted neighbours left out.
const TOTAL = 111;
const cursor = signal(0);
const version = signal(1);
const covered = signal(false);
const columns = signal(false);
const keyed = signal(true);
const shown = signal(true);
const restricted = new Set([13, 14, 40]);
const log = signal<readonly string[]>([]);
let held: (() => void) | undefined;
let handle: VirtualGuideHandle | null = null;
const range = signal("");

function grant(name: string, run: () => void) {
  const stamp = version();
  return () => {
    if (stamp !== version() || covered()) return;
    log.set([...log(), name]);
    run();
  };
}
function move(delta: number) {
  cursor.set(Math.max(0, Math.min(TOTAL - 1, cursor() + delta)));
  version.set(version() + 1);
}
function snapshot(): Guide {
  const at = cursor(), open = !covered();
  const first = Math.max(0, Math.min(at - 4, TOTAL - 9));
  const offer = (name: string, ok: boolean, run: () => void) => open && ok ? grant(name, run) : undefined;
  const none = { label: "", focused: false, selected: false, destructive: false };
  return {
    kind: "guide", keys: true, time: "", channel: "", title: "", description: "", timeSpan: "", source: "",
    theme: { accent: "#64EBC9", background: "#090C13", text: "#FFFFFF", muted: "#B7C2D2" },
    emptyMessage: "", emptyAction: none, menu: none, now: none, groups: none, state: "ready",
    covered: covered(), columnsOpen: columns(), columnsWidth: 0,
    preview: { x: 0, y: 0, width: 0, height: 0, playing: false, focused: false },
    next: { title: "", timeSpan: "" },
    rowUp: offer("-1", at > 0, () => move(-1)),
    rowDown: offer("+1", at < TOTAL - 1, () => move(1)),
    rowsUp: offer("-9", at > 0, () => move(-9)),
    rowsDown: offer("+9", at < TOTAL - 1, () => move(9)),
    rows: Array.from({ length: 9 }, (_, i) => first + i)
      .filter((row) => row === at || !restricted.has(row))
      .map((row) => ({
        rowKey: keyed() && open ? "k" + row : undefined,
        // Neighbours may share their whole visible text.
        channel: "Station", title: "Row " + row, timeSpan: "", state: "title", live: true,
        focused: row === at, next: { title: "", timeSpan: "" },
        select: offer("select " + row, true, () => {}),
      })),
  };
}

// As the host: one immutable frame, and one command identity, per projection.
const read = computed(snapshot);

// Changes from outside, which leave the keyboard's place alone.
const change = {
  epg: () => version.set(version() + 1),
  cover: () => { covered.set(!covered()); version.set(version() + 1); },
  columns: () => { columns.set(!columns()); },
};
for (const [name, run] of Object.entries(change)) host.on(name, run);

const button = (id: string, onPress: () => void) => (
  <View testID={id} accessible role="button" accessibilityLabel={id} style={{ width: 60, height: 20 }} onPress={onPress}><Text>{id}</Text></View>
);

function Screen() {
  const page = createGuideWindow(read);
  const input = createGuideInput(read, () => "native");
  const control = (id: string, move: GuideMove) => (
    <View style={{ width: 60, height: 20 }}>
      <GuideMoveButton window={page} move={move} label={() => id} testID={id}><Text>{id}</Text></GuideMoveButton>
    </View>
  );
  return <View>
    <View style={{ flexDirection: "row" }}>
      {control("up", "rowUp")}{control("down", "rowDown")}
      {control("page-up", "pageUp")}{control("page-down", "pageDown")}
    </View>
    {button("hold", () => { held = page.rowDown(); })}
    <View testID="viewport" style={{ height: 180 }}>
      <VirtualGuide ref={(h) => { handle = h; }} source={page.source} rowHeight={56} rowGap={4} scrollable={input.scrollable}
        renderRow={(slot) => <Text>{() => (slot.focused() ? "> " : "") + slot.title()}</Text>} />
    </View>
  </View>;
}

mount(() => <View style={{ flex: 1 }}>
  <View style={{ flexDirection: "row" }}>
    {button("replay", () => held?.())}
    {button("cover", change.cover)}
    {button("columns", change.columns)}
    {button("unkey", () => keyed.set(!keyed()))}
    {button("toggle", () => shown.set(!shown()))}
    {button("epg", change.epg)}
    {button("look-away", () => handle?.scrollToRow(0, { viewPosition: 0 }))}
    {button("range", () => { const r = handle!.visibleRange(); range.set(r.start + ".." + r.end); })}
    {button("clear", () => log.set([]))}
  </View>
  <Text>{() => "cursor " + cursor()}</Text>
  <Text>{() => "log " + log().join(",")}</Text>
  <Text>{() => "range " + range()}</Text>
  {() => shown() ? <Screen /> : null}
</View>);
