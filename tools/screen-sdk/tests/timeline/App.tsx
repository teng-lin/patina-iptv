import { mount, signal, Text, View } from "nsh";
import { TimelineRow, TimelineRuler, type Guide } from "patina-sdk";

const base = {
  background: "#000000", surface: "#181818", border: "#505050", text: "#ffffff",
  muted: "#dddddd", accent: "#99ddff", onAccent: "#000000", danger: "#ffaaaa",
  hover: "#222222", pressed: "#444444", gap: 6, inset: 12, bodySize: 16,
  titleSize: 24, target: 48, motionMs: 0, radius: 8,
};

const airing = (title: string, startOffsetMinutes: number, endOffsetMinutes: number) =>
  ({ title, timeSpan: title + " time", startOffsetMinutes, endOffsetMinutes });

function Preview() {
  const phase = signal(0);
  const time = () => ["11:45 PM", "00:00", "25:61", "12:15 am", "", "", "Tue 10 · 17:20", "", "", "20:45"][phase()] ?? "";
  const compact = () => phase() === 1;
  const theme = () => phase() === 1 ? { ...base, bodySize: 20 } : base;
  const row = (): Guide["rows"][number] | undefined => {
    const item = {
      channel: "Bay", title: "Reef", state: "title", timeSpan: "23:00–00:00",
      focused: phase() === 1, live: false, startOffsetMinutes: -45, endOffsetMinutes: 15,
      next: { title: "River", timeSpan: "00:15–02:00", startOffsetMinutes: 30, endOffsetMinutes: 135 },
    };
    switch (phase()) {
      case 0: return item;
      case 1: return { ...item, next: { ...item.next, startOffsetMinutes: 5 } };
      case 2: return { ...item, state: "unavailable", next: { ...item.next, startOffsetMinutes: NaN } };
      case 3: return { ...item, startOffsetMinutes: 15, next: { ...item.next, endOffsetMinutes: Infinity } };
      case 4: return { ...item, endOffsetMinutes: -10, next: { ...item.next, startOffsetMinutes: 90 } };
      case 6: return { ...item, state: "gap", next: { ...item.next, startOffsetMinutes: 10 } };
      case 7: return { ...item, startOffsetMinutes: undefined, endOffsetMinutes: undefined,
        next: { title: "", timeSpan: "" } };
      case 8: return { ...item, startOffsetMinutes: 0, endOffsetMinutes: 1,
        next: { ...item.next, startOffsetMinutes: 1, endOffsetMinutes: 30 } };
      // Quarter hours on both sides of the cursor, then a gap.
      case 9: return { ...item, title: "Dunes", startOffsetMinutes: 0, endOffsetMinutes: 15,
        next: airing("Tide", 15, 30), airings: [airing("Early", -45, -15), airing("Reef", -15, 0),
          airing("Dunes", 0, 15), airing("Tide", 15, 30), airing("Shoal", 45, 60)] };
      default: return undefined;
    }
  };
  return (
    <View style={{ flex: 1 }}>
      <View style={{ flexDirection: "row" }}>
        <TimelineRuler testID="scale" time={time} compact={compact} theme={theme} />
      </View>
      <View testID="station" onPress={() => phase.set(phase() + 1)}
        style={{ height: 72, flexDirection: "row" }}>
        <TimelineRow testID="track" row={row} time={time} compact={compact} theme={theme} />
      </View>
      <Text>{"Phase " + phase()}</Text>
    </View>
  );
}
mount(Preview);
