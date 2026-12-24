import { mount, signal, Text, untracked, View } from "nsh";
import { guideServices } from "../../GuideServices";
import type { CatalogFrame, GuideHeaderFrame, MediaCatalogFrame } from "../../native";
import type { Services } from "../../ServiceSDK";

const guide = {
  surface: 0, mount: 2, version: 1, visible: true,
  full: { active: true, covered: false, columnsOpen: false },
} as GuideHeaderFrame;
const channels: CatalogFrame = {
  surface: 0, mount: 7, version: 1, visible: true, group: "Local",
  previous: 0, next: 9, back: 0, groups: [],
  rows: [{ channel: "Garden", title: "Seeds", state: "title", nextTitle: "", tune: 11, preview: 12, record: 13 }],
};
const media: MediaCatalogFrame = {
  surface: 0, mount: 8, version: 1, visible: true,
  movies: { state: "ready", items: [{ title: "Spring", resume: 21 }], more: 0, retry: 0 },
  shows: { state: "ready", items: [], more: 0, retry: 0 },
  recordings: { state: "ready", items: [] },
};

mount(() => {
  const frame = signal(guide), c = signal(channels), m = signal(media);
  const mode = signal("off"), result = signal("");
  let readsC = 0, readsM = 0, current = true;
  let read: () => Services | undefined;
  let held: Services | undefined;
  let replay = () => {};
  function Owner(kind: string) {
    const sources = {
      channels: () => { readsC++; return c(); },
      media: () => { readsM++; return m(); },
    };
    const requested = ["both", "probe", "pair"].includes(kind)
      ? ["channels", "media", "tune", "resume"] : [kind];
    read = guideServices(sources, requested, frame, () => current);
    if (kind === "pair") untracked(() => {
      const second = guideServices({
        channels: () => ({ ...channels, surface: 1 }),
        media: () => ({ ...media, surface: 1 }),
      }, ["channels", "media", "resume"], () => ({ ...guide, surface: 1 }), () => true);
      const other = second();
      const first = read();
      const next = first?.channels()?.next;
      const resume = other?.media()?.movies.items[0]?.resume;
      replay = () => { next?.(); resume?.(); };
    });
    return <Text>{() => {
      const services = read();
      if (!services) return "absent";
      if (kind === "probe") return "ready";
      const group = services.channels()?.group ?? "-";
      const title = services.media()?.movies.items[0]?.title ?? "-";
      return group + "/" + title;
    }}</Text>;
  }
  const actions: Record<string, () => unknown> = {
    pair: () => mode.set("pair"),
    probe: () => mode.set("probe"),
    firstC: () => read()?.channels()?.next?.(),
    firstM: () => read()?.media()?.movies.items[0]?.resume?.(),
    both: () => mode.set("both"), channels: () => mode.set("channels"),
    media: () => mode.set("media"), none: () => mode.set("tune"), off: () => mode.set("off"),
    capture: () => {
      held = read();
      const page = held?.channels(), row = page?.rows[0], movie = held?.media()?.movies.items[0];
      replay = () => { page?.next?.(); row?.tune?.(); row?.preview?.(); row?.record?.(); movie?.resume?.(); };
    },
    replay: () => replay(),
    retired: () => !held?.channels() && !held?.media(),
    same: () => held === read(),
    reset: () => { readsC = readsM = 0; },
    reads: () => Number(readsC > 0) + "/" + Number(readsM > 0),
    cover: () => frame.set({ ...guide, full: { ...guide.full, covered: true } }),
    drawer: () => frame.set({ ...guide, full: { ...guide.full, columnsOpen: true } }),
    inactive: () => frame.set({ ...guide, full: { ...guide.full, active: false } }),
    hidden: () => frame.set({ ...guide, visible: false }),
    restore: () => frame.set(guide),
    redraw: () => frame.set({ ...guide, version: 2 }),
    replace: () => frame.set({ ...guide, mount: 3 }),
    retire: () => { current = false; },
    change: () => { c.set({ ...channels, version: 2, group: "Fresh" }); replay(); },
    movie: () => m.set({ ...media, version: 2, movies: {
      ...media.movies, items: [{ title: "Autumn", resume: 22 }],
    } }),
    withdraw: () => c.set({ ...channels, visible: false }),
    remount: () => m.set({ ...media, mount: 10 }),
    renew: () => c.set(channels),
    foreignC: () => c.set({ ...channels, surface: 1 }),
    foreignM: () => m.set({ ...media, surface: 1 }),
  };
  return <View style={{ flex: 1 }}>
    <Text>{result}</Text>
    {() => mode() === "off" ? <Text>offline</Text> : Owner(mode())}
    {Object.keys(actions).map(id => <View testID={id} style={{ height: 24 }}
      onPress={() => result.set(id + " " + String(actions[id]!()))}><Text>{id}</Text></View>)}
  </View>;
});
