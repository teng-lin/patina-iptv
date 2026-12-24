import { mount, signal, Storage, Text, View } from "nsh";
import { available, Gallery, startGallery } from "./GuideGallery";
import type { Hooks } from "./PluginReload";

const key = "patina.guide-gallery.v1";
const entries = [
  { id: "first", title: "First", installed: true },
  { id: "second-news", title: "Second", installed: false },
  { id: "wrong", title: "Wrong", installed: false },
  { id: "broken", title: "Broken", installed: false },
  { id: "throws", title: "Throws", installed: true },
];

function Fixture() {
  const trace = signal("start");
  const saved = signal("unread");
  const ready = signal("waiting");
  const log = (event: string) => trace.set(trace() + "/" + event);
  const hooks: Hooks[] = [];
  let withhold = false;
  let finish: (ok: boolean) => void = () => {};
  async function load(id: string) {
    log(id);
    if (id === "index") return { entries };
    if (id === "second-news") {
      const ok = await new Promise<boolean>(resolve => { finish = resolve; });
      if (!ok) throw Error("offline");
    }
    return { id, api: id === "wrong" ? 4 : 5 };
  }
  function install(value: unknown, hook?: Hooks) {
    const module = value as {api: number; id?: string};
    const id = module.api === 0 ? "builtin" : module.id;
    log("apply-" + id);
    if (id === "throws") throw Error("cannot install");
    if (id === "broken") hook!.failed();
    else if (hook) { hooks.push(hook); if (!withhold) hook.drawn(); }
  }
  async function start(id: string) {
    await Storage.setItem(key, id);
    await startGallery(load, install);
    ready.set("ready");
  }
  const actions: Record<string, () => void> = {
    missing: () => void startGallery(async id => {
      log(id);
      throw Error("no catalog");
    }, install).catch(() => ready.set("index rejected")),
    empty: () => void startGallery(async id => {
      log(id);
      return { entries: [] };
    }, install).then(() => ready.set("empty catalog")),
    fresh: () => void start("builtin"),
    deferred: () => { withhold = true; void start("builtin"); },
    restore: () => void start("first"),
    absent: () => void start("second-news"),
    accept: () => finish(true),
    reject: () => finish(false),
    stale: () => { hooks[0]!.failed(); log("stale"); },
    fail: () => hooks[hooks.length - 1]!.failed(),
    read: () => void Storage.getItem(key).then(id => saved.set("saved-" + id)),
  };
  return <View style={{ flex: 1 }}>
    <View style={{flexDirection:"row",gap:10}}>
      {Object.keys(actions).map(id => <View testID={id} onPress={actions[id]}><Text>{id}</Text></View>)}
    </View>
    <Text>{trace}</Text><Text>{saved}</Text><Text>{ready}</Text>
    {() => available() ? <Gallery /> : <Text>No gallery</Text>}
  </View>;
}
mount(Fixture);
