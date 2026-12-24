import { computed, mount, Scroll, signal, Text, View, type PanEvent, type ViewRef, type WheelEvent } from "nsh";
import { createGuide, createGuideWindow, createGuideInput, createInputArbiter, type Guide, type WheelOwner } from "patina-sdk";

function Preview() {
  const log = signal("");
  const version = signal(0);
  const mode = signal<WheelOwner>("guide");
  const keys = signal(false);
  const preview = signal(false);
  const destination = signal(0);
  const add = signal(false);
  const scrolled = signal(false);
  const covered = signal(false);
  const pages = signal(false);
  const signed = signal(false);
  const drawer = signal(false);
  const ctl = { label: "Group", focused: false, selected: false, destructive: false };
  const next = { title: "", timeSpan: "" };
  const row = { channel: "A", title: "Test", timeSpan: "09:00", state: "title", live: true, focused: true, next };
  const read = computed((): Guide & { wheelRows?: (steps: number) => void } => {
    const stamp = version();
    const cmd = (s: string) => () => log.set(log() + (stamp === version() ? s + stamp : "!"));
    return {
      ...row, kind: "guide", rows: [
        { ...row, playing: false, select: cmd("S"), menu: cmd("M") },
        { ...row, channel: "B", focused: false, playing: true },
      ], time: "09:00", keys: keys(), description: "", source: "",
      destinationFocus: destination(),
      theme: { accent: "#fff", background: "#000", text: "#fff", muted: "#aaa" },
      emptyMessage: "", emptyAction: ctl, menu: ctl, now: ctl, groups: ctl,
      addPlaylist: { ...ctl, focused: add() },
      covered: covered(), columnsOpen: drawer(), columnsWidth: 0,
      preview: { x: 0, y: 0, width: 0, height: 0, playing: false, focused: preview() },
      rowDown: pages() ? undefined : cmd("D"), rowUp: cmd("U"), rowsDown: cmd("P"),
      later: cmd("R"), earlier: cmd("L"), wheelRows: signed() ? n => cmd("[" + n + "]")() : undefined,
    };
  });
  const input = createGuideInput(read, mode);
  const guide = createGuide(read);
  const page = createGuideWindow(read);
  const defaults = createGuideInput(read);
  const arbiter = createInputArbiter(() => !covered() && !drawer());
  const pan = arbiter.pan(() => read().rowDown);
  const other = arbiter.pan(() => read().later);
  let focus: ViewRef | undefined;
  const point = { x: 0, y: 0 };
  const end: PanEvent = { cancelled: false, origin: point, velocity: point, translation: point };
  const wheel = (y: number, x = 0, lines = false, shift = false, control = false): WheelEvent => ({
    delta: { x, y }, position: point, pagePosition: point, deltaMode: lines ? "lines" : "points",
    modifiers: { shift, control, alt: false, platform: false, altGraph: false },
  });
  const saved = input.wheel();
  const send = (e: WheelEvent) => input.wheel()?.(e);
  const visible = signal(true);
  let late: (() => void) | undefined;
  function Lease() {
    const child = createGuideInput(read);
    const held = child.wheel();
    const gesture = createInputArbiter(() => true).pan(() => read().later);
    late = () => { held?.(wheel(28)); gesture.onPanEnd(end); };
    return <View testID="hold" style={{ height: 24 }} onPress={() => gesture.onPanStart(end)} />;
  }
  // NSH's TS test driver has no wheel injection. Feed the actual event
  // shape here and exercise native responder selection separately with drag.
  const actions: Record<string, () => void> = {
    keys: () => keys.set(!keys()), preview: () => preview.set(!preview()),
    rail: () => destination.set(destination() ? 0 : 1),
    add: () => add.set(!add()),
    detach: () => visible.set(false), late: () => late?.(),
    invalid: () => send(wheel(Number.NaN)), zero: () => send(wheel(0)),
    partial: () => send(wheel(20)), tail: () => send(wheel(16)),
    half: () => send(wheel(14)), up: () => send(wheel(-14)), big: () => send(wheel(84)),
    left: () => send(wheel(0, -50)), right: () => send(wheel(0, 25)),
    shift: () => send(wheel(25, 0, false, true)), ctrl: () => send(wheel(28, 0, false, false, true)),
    drift: () => send(wheel(25, -1, false, true)),
    reverse: () => send(wheel(-50, 1, false, true)),
    sideways: () => send(wheel(-1, 50, false, true)),
    line: () => send(wheel(1, 0, true)), fraction: () => send(wheel(0.5, 0, true)),
    fast: () => send(wheel(-12, 0, true)), cancel: input.cancel, replay: () => saved?.(wheel(28)),
    native: () => mode.set("native"), guide: () => mode.set("guide"), blocked: () => mode.set("blocked"),
    refresh: () => version.set(version() + 1), cover: () => covered.set(!covered()),
    drawer: () => drawer.set(!drawer()), pages: () => pages.set(true), signed: () => signed.set(true),
    start: () => pan.onPanStart(end), end: () => pan.onPanEnd(end),
    stop: () => pan.onPanEnd({ ...end, cancelled: true }), abort: arbiter.cancel,
    competing: () => other.onPanStart(end), release: () => other.onPanEnd(end),
    offers: () => {
      guide.row(0).select()?.();
      guide.row(0).menu()?.();
      page.source().at(0).select?.();
      page.source().at(0).menu?.();
    },
    focus: () => arbiter.focus(focus),
  };
  function ownership(binding: typeof input) {
    if (binding.scrollable()) return binding.wheel() ? "conflict" : "native";
    return binding.wheel() ? "guide" : "blocked";
  }
  return <View style={{ flex: 1 }}>
    <Text>{() => "focus=" + guide.row(0).keyFocused() + " playing=" + guide.row(1).playing()}</Text>
    <Text>{() => "default " + ownership(defaults)}</Text>
    <Text>{() => "events=" + log()}</Text>
    <Text>{() => ownership(input)}</Text>
    <Text>{() => scrolled() ? "moved" : "still"}</Text>
    <View ref={focus} focusable onFocus={() => log.set(log() + "F")} style={{ height: 12 }} />
    <View style={{ flexDirection: "row", flexWrap: "wrap" }}>
      {Object.keys(actions).map(id => <View testID={id} onPress={actions[id]} style={{ width: 68, height: 28 }}>
        <Text>{id}</Text>
      </View>)}
    </View>
    {visible() ? <Lease /> : null}
    <View testID="pan" style={{ height: 60 }} panActivation={{ direction: "right" }}
      onPanStart={pan.enabled() ? pan.onPanStart : undefined}
      onPanEnd={pan.enabled() ? pan.onPanEnd : undefined} />
    <Scroll scrollable={input.scrollable()} style={{ flex: 1 }}
      onScroll={e => { if (e.offset.y > 0) scrolled.set(true); }}>
      <View onWheel={input.wheel()} style={{ height: 1600 }}>
        <View testID="probe-guide-1" style={{ height: 120 }} />
      </View>
    </Scroll>
  </View>;
}
mount(Preview);
