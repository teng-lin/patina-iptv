// Synthetic host harness for mixed/Pressroom.tsx.
// Exercises both pF's NewsFrame contract and ViewSDK Guide structural compatibility,
// reactive host theme inheritance (Built-in / Cinema / UHF / Day / Night),
// offer-keyed command retirement, focus restoration, wheel scrolling, cover, empty, and gaps.
import { computed, keymap, mount, signal, Text, View, type ViewRef } from "nsh";
import { Pressroom, type PressroomFrame } from "../../Pressroom";

const builtinPalette = { background: "#141C21", text: "#FFFFFF", muted: "#A8B3BC", accent: "#3BA7FF" };
const cinemaPalette = { background: "#101820", text: "#FFFFFF", muted: "#BDD3EC", accent: "#74E4C4" };
const uhfPalette = { background: "#FFF8EC", text: "#161E2C", muted: "#404D61", accent: "#873311" };

function Preview() {
  const index = signal(0);
  const mode = signal("normal");
  const route = signal<"builtin" | "cinema" | "uhf">("cinema");
  const version = signal(1);
  const receipt = signal("Idle");
  const focusedKey = signal("");
  const wheelLog = signal("");
  const nodes = new Map<string, ViewRef>();

  const log = (value: string) => () => receipt.set(value);
  const cyclePalette = () => {
    const cur = route();
    route.set(cur === "cinema" ? "uhf" : cur === "uhf" ? "builtin" : "cinema");
    version.set(version() + 1);
  };
  const bump = () => version.set(version() + 1);

  keymap.bind("down", () => index.set(Math.min(8, index() + 1)), { scope: "app" });
  keymap.bind("up", () => index.set(Math.max(0, index() - 1)), { scope: "app" });
  keymap.bind("right", cyclePalette, { scope: "app" });

  const focusable = (key: string) => ({
    ref: (node: ViewRef | null) => {
      if (node) nodes.set(key, node);
      else nodes.delete(key);
    },
    onFocus: () => focusedKey.set(key),
  });

  const read = computed((): PressroomFrame => {
    const phase = mode();
    const activeRoute = route();
    const ver = version();
    const theme =
      activeRoute === "uhf"
        ? uhfPalette
        : activeRoute === "builtin"
          ? builtinPalette
          : cinemaPalette;
    const tag = `${activeRoute}-v${ver}-${phase}`;
    const next = {
      startOffsetMinutes: 40,
      endOffsetMinutes: 100,
      title: "Evening edition",
      timeSpan: "18:00–19:00",
    };
    const rows = Array.from({ length: 9 }, (_, i) => ({
      rowKey: "rk-" + i,
      channel: i === 4 ? "" : i < 2 ? "Twin" : "Studio " + i,
      title: i === 2 ? "" : "Journal " + i,
      startOffsetMinutes: -20,
      endOffsetMinutes: 40,
      state: i === 2 ? "gap" : i === 5 ? "loading" : "title",
      timeSpan: i === 2 ? "bogus" : "17:00–18:00",
      next: i === 2 ? { title: "", timeSpan: "" } : next,
      live: i !== 2 && i !== 5,
      playing: i === 1,
      focused: index() === i,
      select: i === 3 ? undefined : log(tag + " selected " + i),
      menu: i === 3 ? undefined : log(tag + " options " + i),
    }));
    if (phase === "news-only") {
      return {
        theme,
        time: "17:20",
        rows,
        state: "ready",
        emptyMessage: "",
        emptyAction: {
          label: "Refresh",
          run: log(tag + " reload"),
          focused: false,
          selected: false,
          destructive: false,
        },
        rowDown: () => {
          wheelLog.set(wheelLog() + "D");
          index.set(Math.min(8, index() + 1));
        },
        rowUp: () => {
          wheelLog.set(wheelLog() + "U");
          index.set(Math.max(0, index() - 1));
        },
        rowsDown: () => wheelLog.set(wheelLog() + "PD"),
        rowsUp: () => wheelLog.set(wheelLog() + "PU"),
        covered: false,
        listName: "News Only",
        focusable,
      };
    }
    const focused = rows[index()]!;
    return {
      theme,
      time: "17:20",
      rows: phase === "empty" || phase === "empty-disabled" ? [] : rows,
      state: phase === "empty" || phase === "empty-disabled" ? "empty" : "ready",
      listName: activeRoute === "uhf" ? "Breaking Desk" : "All channels",
      channel: focused.channel,
      title: focused.title,
      description: "Afternoon coverage",
      source: "Synthetic Wire",
      emptyMessage: phase === "empty" || phase === "empty-disabled" ? "No stations" : "",
      emptyAction: {
        label: "Refresh",
        run: phase === "empty-disabled" ? undefined : log(tag + " reload"),
        focused: false,
        selected: false,
        destructive: false,
      },
      rowDown: () => {
        wheelLog.set(wheelLog() + "D");
        index.set(Math.min(8, index() + 1));
      },
      rowUp: () => {
        wheelLog.set(wheelLog() + "U");
        index.set(Math.max(0, index() - 1));
      },
      rowsDown: () => wheelLog.set(wheelLog() + "PD"),
      rowsUp: () => wheelLog.set(wheelLog() + "PU"),
      covered: phase === "cover",
      columnsOpen: phase === "panel",
      columnsWidth: 256,
      closeColumns: phase === "panel" ? () => mode.set("normal") : undefined,
      focusable,
    };
  });

  return (
    <View style={{ flex: 1 }}>
      {Pressroom(read)}
      <View style={{ height: 28, flexDirection: "row", gap: 8 }}>
        {["normal", "cover", "empty", "empty-disabled", "panel", "news-only"].map((name) => (
          <View testID={"mode-" + name} onPress={() => { mode.set(name); bump(); }}>
            <Text>{name}</Text>
          </View>
        ))}
        <View testID="cycle-palette" onPress={cyclePalette}>
          <Text testID="route-label">{() => "Route:" + route()}</Text>
        </View>
        <View testID="bump" onPress={bump}>
          <Text>bump</Text>
        </View>
        <Text testID="receipt">{receipt}</Text>
        <Text testID="focused-key">{() => "FocusKey:" + focusedKey()}</Text>
        <Text testID="wheel-log">{() => "Wheel:" + wheelLog()}</Text>
      </View>
    </View>
  );
}

mount(Preview);
