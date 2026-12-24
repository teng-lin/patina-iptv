import { restoreNews } from "./NewsSetting";
import { mount, signal, Storage, Text, View } from "nsh";
import { available, followLayoutChoice, Gallery, layoutInUse, layoutNotice, startGallery } from "./GuideGallery";
import type { Hooks } from "./PluginReload";

const key = "patina.guide-gallery.v1";
function Fixture() {
  const trace = signal("start");
  const saved = signal("unread");
  const ready = signal("waiting");
  // Stands in for the frame of the host's Settings, which carries its last pick.
  const pick = signal({layoutRequest:0, layoutChoice:""});
  const choose = (layoutChoice: string) => () => pick.set({layoutRequest:pick().layoutRequest + 1, layoutChoice});
  followLayoutChoice(pick);
  const log = (event: string) => trace.set(trace() + "/" + event);
  const hooks: Hooks[] = [];
  let withhold = false;
  let finish: (ok: boolean) => void = () => {};
  let mode = "";
  let updated = false;
  const seen = new Set<string>();
  async function load(request: string, local?: boolean) {
    const id = request.replace(/-[0-9]+$/, "");
    log(id);
    if (id === "check" && mode === "offline") throw Error("offline");
    if (id === "index" || id === "check") return {
      release: ["published","offline"].includes(mode) ? "2.0" : undefined, entries: [
      { id: "cinema", title: "Cinema", installed: true, bundled: mode.startsWith("bundled") || mode.startsWith("started"),
        installedVersion: updated ? "2.0" : "1.0", version: "2.0", previousVersion: "1.0",
        updateAvailable: !updated, rollbackAvailable: updated },
      { id: "uhf", title: "UHF", version:"3.0", installed: mode === "throws" || mode.startsWith("bundled") || mode.startsWith("started"),
        bundled: mode.startsWith("bundled") || mode.startsWith("started") },
      { id: "hidden-news", title: "Hidden", installed: true },
    ] };
    if (id === "cinema" && mode === "paused" && !local) throw Error("not cached");
    if (seen.has(request)) throw Error("repeated chunk name");
    seen.add(request);
    if (mode === "bundled" && (request !== "cinema" || !local)) throw Error("unexpected import");
    if (id === "restore-cinema" && mode === "paused") return {paused:true, api:0};
    if ((id === "uhf" && !["wrong","broken","throws"].includes(mode)) ||
        (mode === "hold" && id.includes("-cinema"))) {
      const ok = await new Promise<boolean>(resolve => { finish = resolve; });
      if (!ok) throw Error("offline");
    }
    if (id === "update-cinema") updated = true;
    if (id === "update-cinema" && (mode === "syntax" || mode === "unrecoverable")) throw Error("bad module");
    if (id === "rollback-cinema" && (mode === "denied" || mode === "unrecoverable")) throw Error("missing pin");
    if (id === "rollback-cinema") updated = false;
    if (id.startsWith("remove-")) return {removed:mode !== "refused"};
    return { id:id.replace("restore-", ""), api: mode === "wrong" && id === "uhf" ? 4 : 5 };
  }
  function install(value: unknown, hook?: Hooks) {
    const module = value as {api: number; id?: string};
    const id = module.api === 0 ? "builtin" : module.id;
    log("apply-" + id);
    if (mode === "invalid" && id === "update-cinema") throw Error("invalid view");
    if (mode === "throws" && id === "uhf") throw Error("cannot install");
    if (mode === "broken" && id === "uhf") {
      // First child draws, then another child fails in the same turn.
      hook!.drawn();
      hook!.failed();
      // Observe storage after the queued draw, before any repair writes.
      void Promise.resolve().then(() => Storage.getItem(key)).then(id => saved.set("first-" + id));
    }
    else if (hook) { hooks.push(hook); if (!withhold) hook.drawn(); }
  }
  async function start(name: string) {
    mode = name;
    withhold = ["deferred","startup"].includes(mode) || mode.startsWith("started");
    const id = ["startup","restore","wrong","throws","paused","bundled","bundled-slow","started-once","started-twice","started-old","refused","denied","invalid","syntax","unrecoverable"].includes(mode)
      ? "cinema" : mode === "absent" ? "uhf" : "builtin";
    await Storage.setItem(key, id);
    const starts = ({"started-once":"2.0:1","started-twice":"2.0:2","started-old":"1.0:2"} as Record<string,string>)[mode];
    if (starts) await Storage.setItem("patina.guide-starts.v1", "cinema:" + starts);
    await startGallery(load, install);
    ready.set("ready");
  }
  const actions: Record<string, () => void> = {
    ...Object.fromEntries(["fresh","restore","absent","deferred","wrong","throws","broken",
      "startup","paused","bundled","bundled-slow","started-once","started-twice","started-old","hold","refused","published","offline","denied","invalid","syntax","unrecoverable"].map(name => [name, () => void start(name)])),
    desktop: () => void restoreNews().then(() => ready.set("desktop ready")),
    missing: () => void startGallery(async id => {
      log(id);
      throw Error("no catalog");
    }, install).catch(() => ready.set("index rejected")),
    empty: () => void startGallery(async id => {
      log(id);
      return { entries: [], release:"2.0" };
    }, install).then(() => ready.set("empty catalog")),
    "pick-cinema": choose("cinema"),
    "pick-uhf": choose("uhf"),
    "pick-builtin": choose("builtin"),
    closed: () => pick.set({layoutRequest:0, layoutChoice:""}),
    defer: () => { withhold = true; },
    drawn: () => hooks[hooks.length - 1]!.drawn(),
    accept: () => finish(true),
    reject: () => finish(false),
    stale: () => { hooks[0]!.failed(); log("stale"); },
    fail: () => hooks[hooks.length - 1]!.failed(),
    starts: () => void Storage.getItem("patina.guide-starts.v1").then(n => saved.set("starts-" + (n ?? "none"))),
    read: () => void Storage.getItem(key).then(id => saved.set("saved-" + id)),
  };
  return <View style={{ flex: 1 }}>
    <View style={{flexDirection:"row",flexWrap:"wrap",gap:8}}>
      {Object.keys(actions).map(id => <View testID={id} onPress={actions[id]}><Text>{id}</Text></View>)}
    </View>
    <Text>{trace}</Text><Text>{saved}</Text><Text>{ready}</Text>
    <Text>{() => "layout " + (layoutInUse() ?? "none") + " " + layoutNotice()}</Text>
    {() => available() ? <Gallery /> : <Text>No gallery</Text>}
  </View>;
}
mount(Fixture);
