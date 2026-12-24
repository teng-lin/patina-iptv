import { mount, signal, Storage, Text, View } from "nsh";
import { available, Gallery, startGallery } from "./GuideGallery";
import type { Hooks } from "./PluginReload";

const key = "patina.guide-gallery.v1";
function Fixture() {
  const trace = signal("start");
  const saved = signal("unread");
  const ready = signal("waiting");
  const log = (event: string) => trace.set(trace() + "/" + event);
  const hooks: Hooks[] = [];
  let withhold = false;
  let finish: (ok: boolean) => void = () => {};
  let mode = "";
  const seen = new Set<string>();
  async function load(request: string, local?: boolean) {
    const id = request.replace(/-[0-9]+$/, "");
    log(id);
    if (id === "index") return { entries: [
      { id: "cinema", title: "Cinema", installed: true, updateAvailable: true, bundled: mode === "bundled" },
      { id: "uhf", title: "UHF", installed: mode === "throws" },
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
    if (id.startsWith("remove-")) return {removed:mode !== "refused"};
    return { id:id.replace("restore-", ""), api: mode === "wrong" && id === "uhf" ? 4 : 5 };
  }
  function install(value: unknown, hook?: Hooks) {
    const module = value as {api: number; id?: string};
    const id = module.api === 0 ? "builtin" : module.id;
    log("apply-" + id);
    if (mode === "throws" && id === "uhf") throw Error("cannot install");
    if (mode === "broken" && id === "uhf") hook!.failed();
    else if (hook) { hooks.push(hook); if (!withhold) hook.drawn(); }
  }
  async function start(name: string) {
    mode = name;
    withhold = mode === "deferred" || mode === "startup";
    const id = ["startup","restore","wrong","throws","paused","bundled","refused"].includes(mode)
      ? "cinema" : mode === "absent" ? "uhf" : "builtin";
    await Storage.setItem(key, id);
    await startGallery(load, install);
    ready.set("ready");
  }
  const actions: Record<string, () => void> = {
    ...Object.fromEntries(["fresh","restore","absent","deferred","wrong","throws","broken",
      "startup","paused","bundled","hold","refused"].map(name => [name, () => void start(name)])),
    missing: () => void startGallery(async id => {
      log(id);
      throw Error("no catalog");
    }, install).catch(() => ready.set("index rejected")),
    empty: () => void startGallery(async id => {
      log(id);
      return { entries: [] };
    }, install).then(() => ready.set("empty catalog")),
    defer: () => { withhold = true; },
    drawn: () => hooks[hooks.length - 1]!.drawn(),
    accept: () => finish(true),
    reject: () => finish(false),
    stale: () => { hooks[0]!.failed(); log("stale"); },
    fail: () => hooks[hooks.length - 1]!.failed(),
    read: () => void Storage.getItem(key).then(id => saved.set("saved-" + id)),
  };
  return <View style={{ flex: 1 }}>
    <View style={{flexDirection:"row",flexWrap:"wrap",gap:8}}>
      {Object.keys(actions).map(id => <View testID={id} onPress={actions[id]}><Text>{id}</Text></View>)}
    </View>
    <Text>{trace}</Text><Text>{saved}</Text><Text>{ready}</Text>
    {() => available() ? <Gallery /> : <Text>No gallery</Text>}
  </View>;
}
mount(Fixture);
