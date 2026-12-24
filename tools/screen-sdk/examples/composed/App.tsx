import { computed, signal, Text, View, mount } from "nsh";
import type { ChannelPage, Guide, ExperienceRegistration } from "patina-sdk";
import { createComposition, mountedGuide, views } from "./Plugin";

function Preview() {
  const group = signal(-1),
    offset = signal(0),
    timeline = signal(false);
  const mode = signal("live"),
    route = signal("registry"),
    light = signal(false);
  const receipt = signal("Idle");
  const log = (text: string) => () => receipt.set(text);
  const channels = computed((): ChannelPage | undefined => {
    if (mode() === "expired") return;
    const index = group(),
      n = offset();
    const station = ["Garden", "Studio"][index];
    return {
      group: station ? "Local" : "",
      groups: station
        ? []
        : [0, 1].map((i) => ({
            label: "Local",
            open: () => {
              offset.set(0);
              group.set(i);
            },
          })),
      back: station ? () => group.set(-1) : undefined,
      next: station && !n ? () => offset.set(1) : undefined,
      previous: n && station ? () => offset.set(0) : undefined,
      rows: station
        ? [
            {
              channel: station,
              title: "Edition " + n,
              state: "title",
              nextTitle: "Roundup",
              tune: mode() === "deny" ? undefined : log("Watch " + station + n),
              preview: log("Preview " + station + n),
              record: log("Record " + station + n),
            },
          ]
        : [],
    };
  });
  const control = { label: "", focused: false, selected: false, destructive: false };
  const next = { title: "", timeSpan: "" };
  const read = computed(
    (): Guide => ({
      kind: "guide",
      time: "12:00",
      keys: true,
      next,
      channel: "Forum",
      title: "Debate",
      timeSpan: "",
      theme: light()
        ? { background: "#ffffff", text: "#101010", muted: "#454545", accent: "#003366" }
        : { background: "#101820", text: "#ffffff", muted: "#bdd3ec", accent: "#74e4c4" },
      rows: [
        {
          channel: "Forum",
          title: "Debate",
          next,
          state: "title",
          timeSpan: "",
          live: true,
          playing: true,
          focused: true,
          select: log("Manual selection"),
        },
      ],
      description: "",
      source: "Sample",
      emptyMessage: "",
      emptyAction: control,
      menu: control,
      now: control,
      groups: { ...control, label: "Current guide", run: () => mode.set("drawer") },
      state: "ready",
      covered: mode() === "cover",
      columnsOpen: mode() === "drawer",
      columnsWidth: 180,
      closeColumns: () => mode.set("missing"),
      preview: { x: 0, y: 0, width: 0, height: 0, playing: false, focused: false },
      services: mode() === "missing" ? undefined : { channels, media: () => undefined },
      timeline: timeline(),
      switchPage: () => timeline.set(!timeline()),
      home: mode() === "missing" ? undefined : () => timeline.set(false),
    }),
  );
  const shell = createComposition(read);
  function registration(add: typeof shell.registerPage) {
    let hold: ExperienceRegistration | undefined;
    const toggle = () => {
      if (hold) {
        if (hold.unregister()) hold = undefined;
        return;
      }
      const result = add();
      if (result.ok) hold = result.value;
      else receipt.set("Registration failed");
    };
    toggle();
    return toggle;
  }
  const controls: Record<string, () => void> = {
    renew: () => {
      setTimeout(() => offset.set(1), 300);
    },
    page: registration(shell.registerPage),
    strip: registration(shell.registerStrip),
    back: () => timeline.set(false),
    theme: () => light.set(!light()),
    snapshot: () => route.set("snapshot"),
    mounted: () => route.set("mounted"),
  };
  return (
    <View style={{ flex: 1 }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 10 }}>
        {[...Object.keys(controls), "live", "missing", "expired", "deny", "cover"].map((id) => (
          <View testID={id} onPress={controls[id] ?? (() => mode.set(id))}>
            <Text>{id}</Text>
          </View>
        ))}
        <Text>{receipt}</Text>
      </View>
      {() =>
        route() === "snapshot" ? views.guide(read()) : route() === "mounted" ? mountedGuide(read) : shell.render()
      }
    </View>
  );
}
mount(Preview);
