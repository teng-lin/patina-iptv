// Drives the real Sports slot and reloader. Each package keeps the commands of
// every draw, as a timer in it could, so a test can send them later.
import { batch, mount, signal, Text, View } from "nsh";
import { pluginReloader } from "../../PluginReload";
import type { Screen } from "../../SlotSDK";
import { installPlugin, sportsSlot } from "../../SportsSlot";

type Slot = Parameters<typeof sportsSlot>;
type Commands = Record<string, () => void>;
const draws: Record<string, Commands[]> = {};
const keep = (name: string, commands: Commands) => { (draws[name] ??= []).push(commands); };

const sent = signal("");
const log = signal("");
const refresh = signal(0);
const second = signal(false);
let settle: (module: unknown) => void;

const game = { id: "g", title: "Synthetic game", live: true, action: 11, detailsAction: 12 };
const frame = (surface: number) => ({
  surface, mount: 1, version: 1, spotlight: {}, rail: {}, events: [game, { ...game, live: false }], back: 13,
}) as unknown as Slot[0];

type End = "draws" | "throws" | "declines";
function finish(name: string, end: End) {
  if (end === "throws") throw new Error("synthetic");
  return end === "draws" ? <Text testID="sports">{"Sports " + name}</Text> : null;
}
const semantic = (name: string, end: End = "draws") => ({
  api: 5, sports: { api: 2, geometry: "rail", render: (screen: Screen) => {
    const [live, later] = screen.games;
    keep(name, { watch: live!.watch, open: later!.watch, details: live!.details, back: screen.back });
    return finish(name, end);
  } },
});
const raw = (name: string) => ({
  api: 5, sports: { api: 1, geometry: "rail", render: (...[panel, send, preview, navigation]: Slot) => {
    keep(name, { raw: () => send(panel.back) });
    return <View>{finish(name, "draws")}{preview()}{navigation()}</View>;
  } },
});
// One window's draw fails and the other's does not.
const partial = (name: string) => {
  const drawn = semantic(name).sports.render;
  let count = 0;
  return { api: 5, sports: { api: 2, geometry: "rail", render: (screen: Screen) =>
    ++count === 2 ? finish(name, "throws") : drawn(screen) } };
};
const A = semantic("A");
const builds: Record<string, unknown> = {
  A, R: raw("R"), B: semantic("B"),
  T: semantic("T", "throws"), N: semantic("N", "declines"),
  half: { ...semantic("half"), get guideNavigation() { throw new Error("synthetic"); } },
  P: partial("P"),
};

// SportsSlot installs the stock placeholder first, as in every build.
await import("../../Plugin");
await Promise.resolve();
installPlugin(A);
void pluginReloader({
  load: () => new Promise((resolve) => { settle = resolve; }),
  install: installPlugin,
  report: (build, outcome) => log.set(log() + `[${build} ${outcome}]`),
}, A)();

const button = (id: string, onPress: () => void) => (
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={onPress}><Text>{id}</Text></View>
);
/** Sends everything one draw of a package was given. */
const send = (name: string, draw: "first" | "last") => {
  sent.set("");
  const all = draws[name] ?? [];
  const kept = all[draw === "first" ? 0 : all.length - 1];
  if (!kept) throw new Error(`${name} never drew`);
  for (const run of Object.values(kept)) run();
};
const replay = (name: string, draw: "first" | "last") =>
  button(`${draw}-${name}`, () => send(name, draw));
const slot = (surface: number) => sportsSlot(
  frame(surface),
  (action) => sent.set(`${sent()} ${surface}:${action}`),
  () => <Text>{"Preview " + surface}</Text>,
  () => <Text>{"Rail " + surface}</Text>,
);

mount(() => (
  <View style={{ flex: 1 }}>
    <View style={{ flexDirection: "row", flexWrap: "wrap" }}>
      {Object.keys(builds).map((name) => button("offer-" + name, () => settle(builds[name])))}
      {["A", "R", "B", "T", "N", "P"].flatMap((name) => [replay(name, "first"), replay(name, "last")])}
      {button("refresh", () => refresh.set(refresh() + 1))}
      {button("second-window", () => { second.set(true); })}
      {["P", "T"].map((name) => button("install-" + name, () => installPlugin(builds[name])))}
      {button("replace-and-send", () => batch(() => {
        installPlugin(builds.B);
        send("A", "last"); // The batch holds the redraw back until it ends.
      }))}
    </View>
    <Text>{() => `Sent${sent()}.`}</Text>
    <Text>{() => "Log " + log()}</Text>
    <Text>{() => "Draw " + refresh()}</Text>
    <View style={{ height: 60 }}>{() => { refresh(); return slot(0); }}</View>
    <View style={{ height: 60 }}>{() => second() ? slot(1) : null}</View>
  </View>
));
