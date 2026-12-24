// The real gallery, slots, playback leases and retry card around the pinned
// guides. Only model.ts, the module loader and the player are synthetic.
import { onStatus } from "./desktop";
import { cleanup, keymap, mount, signal, Storage, Text, View } from "nsh";
import { liveView } from "./FullViews";
import { available, Gallery, startGallery } from "./GuideGallery";
import { createPlayback, playbackOffer, type PlaybackGrant } from "./playback";
import { PlayerStatus } from "./PlayerStatus";
import { screenSelection } from "./ScreenSlot";
import { installPlugin } from "./SportsSlot";
import type { Guide } from "./ViewSDK";
import * as host from "./model";
import { fault } from "./config";
import * as cinema from "./Cinema.js";
import * as uhf from "./Uhf.js";

type Module = { api: number; mountedGuide: (read: () => Guide) => unknown };
let playerMounts = 0;
let guideMounts = 0;
let held: (() => void) | undefined;
let heldRetry: (() => void) | undefined;
let heldResume: (() => void) | undefined;
let read: (() => Guide) | undefined;
// One weak reference per guide mount. A retired mount must become collectable.
const mounts: WeakRef<object>[] = [];
const hoard: unknown[] = [];
const epoch = signal(0);
const beat = signal(0);
const alive = () => {
  for (let i = mounts.length; i--;) if (!mounts[i]!.deref()) mounts.splice(i, 1);
  return mounts.length;
};

// Observes the frames a guide receives without changing what it draws.
function observed(module: unknown): Module {
  const source = module as Module;
  return { ...source, mountedGuide: (next) => {
    guideMounts++;
    mounts.push(new WeakRef(next));
    if (fault === "retain-mounts") hoard.push(next);
    if (fault === "grow-memory") hoard.push(new Uint8Array(32 << 10).fill(guideMounts));
    if (fault === "remount-player" && guideMounts === 3) queueMicrotask(() => epoch.set(1));
    read = next;
    return source.mountedGuide(next);
  } };
}
let loads = 0;
let lastLoaded = "";
let failedDraws = 0;
const fail = (): never => {
  failedDraws++;
  throw new Error("synthetic draw failure");
};
const modules: Record<string, () => unknown> = {
  cinema: () => first,
  uhf: () => second,
  broken: () => ({ api: 5, views: { guide: fail }, mountedGuide: fail }),
  refused: () => ({ api: 4, screens: {} }),
  offline: () => { throw new Error("synthetic load failure"); },
};
const first = observed(cinema), second = observed(uhf);
let failure: string | undefined;
const entries = ["cinema", "uhf"].map((id) => ({ id, title: id, installed: true }));

await Storage.setItem("patina.guide-gallery.v1", "cinema");
void startGallery(async (request) => {
  if (request === "index") return { entries };
  if (request === "ready") return;
  const id = failure ?? request.replace(/-[0-9]+$/, "").replace(/^restore-/, "");
  loads++;
  lastLoaded = id;
  failure = undefined;
  return modules[id]!();
}, installPlugin);

const button = (id: string, onPress: () => void) =>
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={onPress}><Text>{id}</Text></View>;

function Player() {
  const mounted = ++playerMounts;
  const timer = setInterval(host.tick, 1000);
  cleanup(() => clearInterval(timer));
  // A new lease for each playing spell, as the host grants it.
  let live: { on: boolean } | undefined;
  const grant = (): PlaybackGrant | undefined => {
    if (!host.playing()) { if (live) live.on = false; live = undefined; last = undefined; return; }
    if (!live) {
      const lease = live = { on: true };
      last = Object.freeze({ current: () => lease.on, resume: true });
    }
    return last;
  };
  let last: PlaybackGrant | undefined;
  const commands = createPlayback(grant).bind(() => playbackOffer(
    grant(), { surface: 0, mount: 1, version: 1, visible: true }, { resume: 1 },
    () => { host.counts.resumes++; },
  ));
  return <View testID="player" style={{ height: 40 }}>
    <Text>{() => `Player ${mounted}`}</Text>
    {button("resume", () => { heldResume = commands()?.resume; heldResume?.(); })}
  </View>;
}

mount(() => {
  onStatus((stamp) => {
    heldRetry = () => host.retry(stamp);
    host.retry(stamp);
    if (fault === "double-open") host.counts.opens++;
  });
  screenSelection();
  const report = signal("{}");
  // Work that grows with every guide mounted so far, and keeps nothing.
  const pileUp = () => { if (fault === "pile-up") for (let i = 0; i < guideMounts; i++) beat.set(beat() + 1); };
  // Far too small for the resident memory limit to see. memory.py must.
  const leakKey = () => { if (fault === "leak-keys") hoard.push(new Uint8Array(1 << 10)); };
  keymap.bind("down", () => { pileUp(); leakKey(); if (fault !== "lose-key" || host.counts.moves !== 30) host.move(1); }, { scope: "app" });
  keymap.bind("up", () => host.move(-1), { scope: "app" });
  const actions: Record<string, () => void> = {
    ...Object.fromEntries(["broken","refused","offline"].map(id => [id, () => { failure = id; }])),
    hold: () => { held = read?.().rows[0]?.select; },
    // Commands an earlier guide, session or retry card offered.
    "replay-guide": () => held?.(),
    "replay-retry": () => heldRetry?.(),
    "replay-resume": () => heldResume?.(),
    stall: () => host.interrupt(false),
    drop: () => host.interrupt(true),
    heal: () => { if (fault !== "stay-stalled") host.heal(); },
    read: () => report.set(JSON.stringify({
      ...host.snapshot(), playerMounts, guideMounts, alive: alive(), held: !!held, loads, lastLoaded, failedDraws,
    })),
  };
  return <View style={{ flex: 1 }}>
    {() => { epoch(); return <Player />; }}
    <View style={{ flexDirection: "row", gap: 6 }}>{Object.keys(actions).map((id) => button(id, actions[id]!))}</View>
    <Text testID="report">{() => "report " + report()}</Text>
    <Text>{() => "beat " + beat()}</Text>
    <View style={{ height: 420 }}>{() => available() ? <Gallery /> : <Text>No gallery</Text>}</View>
    <View style={{ height: 720 }}>{() => liveView(host.guide, host.dispatch)}</View>
    <View style={{ height: 200 }}>{() => PlayerStatus(host.status())}</View>
  </View>;
});
