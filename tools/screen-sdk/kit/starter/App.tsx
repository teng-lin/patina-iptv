import { mount, signal, Text, View } from "nsh";
import type { Guide } from "patina-sdk";
import { api, mountedGuide, views } from "./Plugin";

// Synthetic host for local tests. Only Plugin.tsx is packaged.
function Preview() {
  const result = signal("No selection");
  const phase = signal(0);
  const keys = signal(true);
  const next = { title: "", timeSpan: "" };
  const ctl = { label: "", focused: false, selected: false, destructive: false };
  function frame(name: string, covered = false): Guide {
    const row = {
      channel: name, title: "Morning", timeSpan: "09:00", state: "title",
      live: true, focused: true, next, select: () => result.set("Selected " + name),
    };
    return {
      kind: "guide", time: "09:00", keys: true, rows: [row], next,
      theme: { accent: "#a7d8ff", background: "#172331", text: "#ffffff", muted: "#aaaaaa" },
      channel: name, title: row.title, timeSpan: row.timeSpan, description: "", source: "",
      emptyMessage: "", emptyAction: ctl, menu: ctl, now: ctl, groups: ctl,
      state: "ready", covered, columnsOpen: false, columnsWidth: 0,
      preview: { x: 0, y: 0, width: 0, height: 0, playing: false, focused: false },
    };
  }
  const frames = [frame("River"), frame("Hill"), frame("Hill", true),
    { ...frame("Empty"), rows: [], emptyMessage: "No scheduled channels" }];
  const pointerFrames = frames.map(frame => ({ ...frame, keys: false }));
  const fallback = frame("Garden");
  return (
    <View style={{ flex: 1 }}>
      <Text>API {api}</Text>
      <Text>{() => result()}</Text>
      <View testID="mode" onPress={() => keys.set(!keys())}>
        <Text>Switch input</Text>
      </View>
      <View testID="advance" onPress={() => phase.set((phase() + 1) % frames.length)}>
        <Text>Change frame</Text>
      </View>
      <View testID="live" style={{ flex: 1 }}>
        {mountedGuide(() => keys() ? frames[phase()] : pointerFrames[phase()])}
      </View>
      <View testID="legacy" style={{ flex: 1 }}>{views.guide(fallback)}</View>
    </View>
  );
}
mount(Preview);
