// Drives the real reloader and slots. `offer` stands in for the host, which holds
// each import until the author approves a build.
import "./desktop";
import { mount, signal, Text, View } from "nsh";
import { liveView } from "../../FullViews";
import { pluginReloader } from "../../PluginReload";
import { screenSelection } from "../../ScreenSlot";
import { installPlugin, sportsSlot } from "../../SportsSlot";
import type { Guide } from "../../ViewSDK";
import type { GuideHeaderFrame } from "../../native";

const source = signal({
  surface: 0, mount: 1, version: 1, channelName: "Garden",
  lineup: [{ channel: "Garden", title: "Seeds", next: {}, airings: [], select: 7 }],
  lineupNext: {}, full: { active: true, covered: false, state: "ready" },
} as unknown as GuideHeaderFrame);
const log = signal("");
const sent = signal(0);
const taps = signal(0);
let playerMounts = 0;
let held: (() => void) | undefined;
let settle: { resolve: (module: unknown) => void; reject: (error: Error) => void };
const asked = signal(0);

function guide(name: string) {
  return {
    api: 5,
    views: {
      guide: (g: Guide) => {
        held ??= g.rows[0]?.select;
        return <Text testID="view">{"View " + name}</Text>;
      },
    },
    sports: { api: 2, geometry: "rail", render: () => <Text>{"Sports " + name}</Text> },
  };
}
const fail = (): never => { throw new Error("synthetic"); };
const later = signal(false);
const builds: Record<string, () => unknown> = {
  B: () => guide("B"),
  C: () => guide("C"),
  api4: () => ({ ...guide("X"), api: 4 }),
  empty: () => ({ api: 5, views: {} }),
  unreadable: () => ({ api: 5, get views() { return fail(); } }),
  half: () => ({ ...guide("X"), get mountedGuide() { return fail(); } }),
  throws: () => ({ api: 5, views: { guide: fail } }),
  mount: () => ({ ...guide("X"), mountedGuide: fail }),
  sports: () => ({ ...guide("X"), sports: { api: 2, geometry: "rail", render: fail } }),
  later: () => ({ api: 5, views: { guide: () => later() ? fail() : <Text>View late</Text> } }),
};

// SportsSlot installs the stock placeholder first, as in every build.
await import("../../Plugin");
await Promise.resolve();
const startup = guide("A");
installPlugin(startup);
void pluginReloader({
  load: (build) => new Promise((resolve, reject) => { asked.set(build); settle = { resolve, reject }; }),
  install: installPlugin,
  report: (build, outcome) => log.set(log() + `[${build} ${outcome}]`),
}, startup)();

const button = (id: string, onPress: () => void) => (
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={onPress}><Text>{id}</Text></View>
);
// Stands for the shell and the player: outside every slot, with state of its own.
function Player() {
  const mounted = ++playerMounts;
  return <View testID="player" onPress={() => taps.set(taps() + 1)}><Text>{() => `Player ${mounted} taps ${taps()}`}</Text></View>;
}
const panel = {
  spotlight: {}, rail: {}, events: [], back: 0,
} as unknown as Parameters<typeof sportsSlot>[0];

mount(() => {
  const selection = screenSelection();
  return <View style={{ flex: 1 }}>
    <Player />
    <View style={{ flexDirection: "row", flexWrap: "wrap" }}>
      {Object.keys(builds).map((name) => button("offer-" + name, () => settle.resolve(builds[name]!())))}
      {button("offer-broken", () => settle.reject(new Error("synthetic start failure")))}
      {button("close", () => settle.reject(new TypeError(`could not load chunk 'PluginReload-${asked()}.js': closed`)))}
      {button("break", () => later.set(true))}
      {button("replay", () => held?.())}
    </View>
    <Text>{() => `Sent ${sent()}`}</Text>
    <Text>{() => `Asked ${asked()}`}</Text>
    <Text>{() => "Log " + log()}</Text>
    <Text>{() => "Selected " + selection()}</Text>
    <View style={{ height: 60 }}>{() => liveView(source, () => sent.set(sent() + 1))}</View>
    <View style={{ height: 60 }}>{() => sportsSlot(panel, () => {}, () => null as never, () => null as never)}</View>
  </View>;
});
