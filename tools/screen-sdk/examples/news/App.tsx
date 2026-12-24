import { computed, keymap, mount, signal, Text, View } from "nsh";
import type { Guide } from "patina-sdk";
import { createNewsGuide, mountedGuide, views } from "./Plugin";

// Only the synthetic host chooses colors. Both paths use the same plugin.
const day = { background: "#fffaf1", text: "#161e2c", muted: "#404d61", accent: "#873311" };
const night = { background: "#101820", text: "#ffffff", muted: "#bdd3ec", accent: "#74e4c4" };

function Preview() {
  const index = signal(0);
  const mode = signal("normal");
  const light = signal(false);
  const receipt = signal("Idle");
  const log = (value: string) => () => receipt.set(value);
  const toggle = () => light.set(!light());
  const control = { label: "", focused: false, selected: false, destructive: false };
  keymap.bind("down", () => index.set(Math.min(8, index() + 1)), { scope: "app" });
  keymap.bind("up", () => index.set(Math.max(0, index() - 1)), { scope: "app" });
  keymap.bind("right", toggle, { scope: "app" });

  const read = computed((): Guide => {
    const phase = mode();
    const theme = light() ? day : night;
    const edition = light() ? "day" : phase;
    const next = {
      startOffsetMinutes: 40,
      endOffsetMinutes: 100,
      title: "Evening edition",
      timeSpan: "18:00–19:00",
    };
    const rows = Array.from({ length: 9 }, (_, i) => ({
      channel: i === 4 ? "" : i < 2 ? "Twin" : "Studio " + i,
      title: i === 2 ? "" : "Journal " + i,
      startOffsetMinutes: -20,
      endOffsetMinutes: 40,
      state: i === 2 ? "gap" : "title",
      timeSpan: i === 2 ? "bogus" : "17:00–18:00",
      next: i === 2 ? { title: "", timeSpan: "" } : next,
      live: i !== 2,
      playing: i === 1,
      focused: index() === i,
      logo:
        i > 1
          ? undefined
          : () => (
              <Text testID={"fixture-logo-" + i} style={{ color: theme.text }}>
                {edition + " icon " + i}
              </Text>
            ),
      select: i === 3 ? undefined : log(edition + " selected " + i),
      menu: i === 3 ? undefined : log("Options " + i),
    }));
    const focused = rows[index()]!;
    return {
      kind: "guide",
      time: "17:20",
      keys: true,
      rows: phase === "empty" ? [] : rows,
      next,
      theme,
      channel: focused.channel,
      title: focused.title,
      timeSpan: focused.timeSpan,
      description: "Afternoon coverage",
      source: "Sample",
      emptyMessage: phase === "empty" ? "No stations" : "",
      emptyAction: { ...control, label: "Refresh", run: log("Reload") },
      menu: control,
      now: { ...control, run: log("Now requested") },
      groups: { ...control, label: "Regions", run: log("Pick region") },
      rowDown: () => index.set(Math.min(8, index() + 1)),
      rowUp: () => index.set(Math.max(0, index() - 1)),
      earlier: log("Earlier"),
      later: log("Later"),
      state: "ready",
      covered: phase === "cover",
      columnsOpen: phase === "panel",
      columnsWidth: 256,
      closeColumns: phase === "panel" ? () => mode.set("normal") : undefined,
      preview: { x: 0, y: 0, width: 0, height: 0, playing: false, focused: false },
    };
  });

  const route = computed(() => (mode() === "snapshot" || mode() === "embed" ? mode() : "mounted"));
  let mounts = 0;
  const embedded = createNewsGuide(() => {
    const mountNumber = ++mounts;
    return <Text style={{ color: read().theme.text }}>{"Desk " + mountNumber}</Text>;
  });
  return (
    <View style={{ flex: 1 }}>
      {() =>
        route() === "snapshot"
          ? views.guide(read())
          : route() === "embed"
            ? embedded.mountedGuide(read)
            : mountedGuide(read)
      }
      <View style={{ height: 28, flexDirection: "row", gap: 10 }}>
        {["cover", "empty", "snapshot", "swap", "panel", "embed"].map((name) => (
          <View testID={name} onPress={() => mode.set(name)}>
            <Text>{name}</Text>
          </View>
        ))}
        <View testID="palette" onPress={toggle}>
          <Text>{light() ? "Day" : "Night"}</Text>
        </View>
        <Text>{receipt}</Text>
      </View>
    </View>
  );
}

mount(Preview);
