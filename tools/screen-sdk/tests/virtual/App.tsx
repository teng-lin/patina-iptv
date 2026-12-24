import { mount, signal, Text, View } from "nsh";
import {
  VirtualGuide,
  virtualSourceFromGuide,
  type VirtualGuideHandle,
  type VirtualGuideSource,
  type VisibleRange,
} from "./patina-sdk/virtual";
import type { Guide } from "./patina-sdk/ViewSDK";

export default function App() {
  const rowCount = signal(10_000);
  const focusIndex = signal(0);
  const covered = signal(false);
  const offerVersion = signal(1);
  const offerRetired = signal(false);
  const lastAction = signal("none");
  const edgeStartCount = signal(0);
  const edgeEndCount = signal(0);
  const rangeText = signal("range:-1..-1/0");
  let atReadCount = 0;
  const readsText = signal("reads:0");
  const guideEdgeCount = signal(0);
  const scrollableFlag = signal(true);

  let handle: VirtualGuideHandle | null = null;
  const mountedText = signal("mounted:0");

  // Maintain stable offer function identity per (index, version) so OfferButton
  // replaces its target only when offerVersion or offerRetired actually changes.
  const offerCache = new Map<string, () => void>();
  function offerFor(index: number, version: number): () => void {
    const k = `${index}:${version}`;
    let fn = offerCache.get(k);
    if (!fn) {
      fn = () => {
        lastAction.set(`selected:ch-${index}:v${version}`);
      };
      offerCache.set(k, fn);
    }
    return fn;
  }

  const source = (): VirtualGuideSource => {
    const len = rowCount();
    const focus = focusIndex();
    const isCovered = covered();
    const ver = offerVersion();
    const retired = offerRetired();
    return {
      length: len,
      focusIndex: focus,
      covered: isCovered,
      onPageStart: () => {
        edgeStartCount.set(edgeStartCount() + 1);
      },
      onPageEnd: () => {
        edgeEndCount.set(edgeEndCount() + 1);
      },
      at(index: number) {
        atReadCount += 1;
        return {
          key: `ch-${index}`,
          channel: `CH ${index}`,
          title: `Show ${index} v${ver}`,
          focused: index === focus,
          select: retired ? undefined : offerFor(index, ver),
        };
      },
    };
  };

  // Nine-row Guide adapter test: mounting a short page must NOT trigger rowsUp/rowsDown.
  const showNineRowGuide = signal(false);
  const sampleGuide = signal<Guide>({
    kind: "guide",
    theme: { accent: "#64EBC9", background: "#090C13", text: "#FFFFFF", muted: "#B7C2D2" },
    keys: false,
    next: { title: "Late Show", timeSpan: "5:00 - 6:00" },
    time: "4:00 PM",
    channel: "Adapter 0",
    title: "Evening News",
    description: "",
    timeSpan: "4:00 - 5:00",
    source: "Test",
    emptyMessage: "Empty",
    emptyAction: { label: "", focused: false, selected: false, destructive: false },
    menu: { label: "Options", focused: false, selected: false, destructive: false },
    now: { label: "Now", focused: false, selected: false, destructive: false },
    groups: { label: "All", focused: false, selected: false, destructive: false },
    state: "ready",
    covered: false,
    columnsOpen: false,
    columnsWidth: 0,
    preview: { x: 0, y: 0, width: 0, height: 0, playing: false, focused: false },
    rowsUp: () => guideEdgeCount.set(guideEdgeCount() + 1),
    rowsDown: () => guideEdgeCount.set(guideEdgeCount() + 10),
    rows: Array.from({ length: 9 }, (_, i) => ({
      channel: `Adapter ${i}`,
      title: `Evening News ${i}`,
      timeSpan: "4:00 - 5:00",
      state: "title",
      live: true,
      focused: i === 0,
      next: { title: "Late Show", timeSpan: "5:00 - 6:00" },
      select: () => lastAction.set(`selected:adapter-${i}`),
    })),
  });
  const adapted = virtualSourceFromGuide(sampleGuide, {
    keyOf: (_, i) => `adapter-${i}`,
  });

  function syncStats() {
    mountedText.set(`mounted:${handle?.mountedCount() ?? 0}`);
    readsText.set(`reads:${atReadCount}`);
    const r = handle?.visibleRange();
    if (r) rangeText.set(`range:${r.start}..${r.end}/${r.count}`);
  }

  return (
    <View style={{ flex: 1, height: 600, width: 800, backgroundColor: "#0e1520" }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 4 }}>
        <View testID="btn-stats" accessible role="button" accessibilityLabel="Read stats" style={{ width: 42, height: 24 }} onPress={syncStats}><Text>S</Text></View>
        <View testID="btn-focus-5000" accessible role="button" accessibilityLabel="Focus 5000" style={{ width: 42, height: 24 }} onPress={() => { focusIndex.set(5000); syncStats(); }}><Text>5k</Text></View>
        <View testID="btn-focus-9995" accessible role="button" accessibilityLabel="Focus 9995" style={{ width: 42, height: 24 }} onPress={() => { focusIndex.set(9995); syncStats(); }}><Text>9k</Text></View>
        <View testID="btn-focus-2" accessible role="button" accessibilityLabel="Focus 2" style={{ width: 42, height: 24 }} onPress={() => { focusIndex.set(2); syncStats(); }}><Text>2</Text></View>
        <View testID="btn-replace-offer" accessible role="button" accessibilityLabel="Replace offer" style={{ width: 42, height: 24 }} onPress={() => offerVersion.set(offerVersion() + 1)}><Text>R</Text></View>
        <View testID="btn-retire-offer" accessible role="button" accessibilityLabel="Retire offer" style={{ width: 42, height: 24 }} onPress={() => offerRetired.set(!offerRetired())}><Text>X</Text></View>
        <View testID="btn-toggle-cover" accessible role="button" accessibilityLabel="Toggle cover" style={{ width: 42, height: 24 }} onPress={() => covered.set(!covered())}><Text>C</Text></View>
        <View testID="btn-empty" accessible role="button" accessibilityLabel="Set empty" style={{ width: 42, height: 24 }} onPress={() => { rowCount.set(rowCount() === 0 ? 10_000 : 0); syncStats(); }}><Text>E</Text></View>
        <View testID="btn-test-adapter" accessible role="button" accessibilityLabel="Test adapter" style={{ width: 42, height: 24 }} onPress={() => showNineRowGuide.set(!showNineRowGuide())}><Text>A</Text></View>
      </View>

      <Text testID="stat-action">{() => lastAction()}</Text>
      <Text testID="stat-mounted">{() => mountedText()}</Text>
      <Text testID="stat-range">{() => rangeText()}</Text>
      <Text testID="stat-reads">{() => readsText()}</Text>
      <Text testID="stat-edges">{() => `edges:${edgeStartCount()}/${edgeEndCount()}/${guideEdgeCount()}`}</Text>

      <View style={{ flex: 1, minHeight: 0 }}>
        {() => showNineRowGuide() ? (
          <VirtualGuide
            testID="vguide-adapter"
            source={adapted}
            rowHeight={54}
            rowGap={6}
            scrollable={scrollableFlag}
          />
        ) : (
        <VirtualGuide
          testID="vguide"
          source={source}
          rowHeight={54}
          rowGap={6}
          scrollable={scrollableFlag}
          edgeThreshold={2}
          onVisibleRangeChange={(r: VisibleRange) => {
            rangeText.set(`range:${r.start}..${r.end}/${r.count}`);
            mountedText.set(`mounted:${handle?.mountedCount() ?? 0}`);
          }}
          empty={() => <Text testID="vguide-empty">No virtual channels</Text>}
          ref={(h) => {
            handle = h;
          }}
        />
        )}
      </View>
    </View>
  );
}
mount(App);
