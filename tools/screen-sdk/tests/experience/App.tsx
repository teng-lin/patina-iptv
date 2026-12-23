import { mount, signal, Text, View } from "nsh";
import { createExperiences, defineExperience, type Experience, type ExperienceRegistration,
  type OfferedDestination } from "./patina-sdk/experience";
import { OfferButton } from "./patina-sdk/targets";

// A synthetic shell. Every scenario writes what it saw to id:result.
type Services = { guide: () => string; tune: () => void; notes: () => string };
const { destination, component, experience } = defineExperience<Services>();

function App() {
  const result = signal("ready");
  const page = signal<OfferedDestination | undefined>(undefined);
  const title = signal("Morning");
  const allowed = signal<Partial<Services>>({ guide: () => title(), tune: () => count("tune") });
  const shown = signal(true);
  const inside = signal("");
  const replaced = signal(false);
  // What the next press inside the page also does, so that focus never leaves it.
  let armed: (() => void) | undefined;
  const calls: Record<string, number> = {};
  function count(name: string) { calls[name] = (calls[name] ?? 0) + 1; }
  const show = (value: unknown) => result.set(JSON.stringify(value));

  const news = (over: Partial<Experience<Services>> = {}): Experience<Services> => experience({
    schema: 1, id: "news", title: "News", capabilities: ["guide", "tune"],
    destinations: [destination({
      id: "headlines", title: "Headlines", needs: ["guide"], wants: ["tune"],
      render: ({ use }) => {
        count("news mounted");
        return <View>
          <Text testID="story">{() => "News " + (use("guide")?.() ?? "withdrawn")}</Text>
          <View testID="inside" focusable accessible role="button" accessibilityLabel="Inside" style={{ height: 24 }}
            onFocus={() => inside.set("inside focused")} onBlur={() => inside.set("")}
            onPress={() => { const tune = use("tune"); if (tune) tune(); else count("no tune"); armed?.(); }} />
        </View>;
      },
    })],
    ...over,
  });
  const music = (over: Partial<Experience<Services>> = {}): Experience<Services> => experience({
    schema: 1, id: "music", title: "Music",
    destinations: [destination({ id: "songs", title: "Songs", render: () => { count("songs mounted"); return <Text testID="songs">Songs page</Text>; } })],
    components: [component({ id: "ticker", slot: "header", render: () => { count("ticker mounted"); const first = title(); return <Text testID="ticker">Ticker {first}</Text>; } })],
    themes: [{ id: "ink", title: "Ink", options: { mode: "extend", tokens: { accent: "#ffaa00" } } }],
    ...over,
  });

  function Shell() {
    const shell = createExperiences<Services>({
      capabilities: ["guide", "tune", "notes"], grants: () => allowed(), reserved: ["home"],
      open: entry => { count("open " + entry.id); page.set(entry); },
    });
    // Nothing draws this one, so nothing but the registry itself watches its grants.
    const unseen = createExperiences<Services>({ capabilities: ["guide", "tune"], grants: () => allowed(), open: () => count("unseen") });
    unseen.register(news());
    const quiet = unseen.destination("headlines")!;
    const holds: Record<string, ExperienceRegistration> = {};
    const add = (value: Experience<Services>) => {
      const r = shell.register(value);
      if (r.ok) holds[r.value.id] = r.value;
      return r;
    };
    const codes = (r: ReturnType<typeof shell.register> | ReturnType<typeof shell.change>) =>
      r.ok ? "ok" : r.issues.map(i => i.code + " " + i.path);
    const ids = () => shell.destinations().map(d => d.id);
    const bad = (value: unknown) => codes(shell.change({ add: [value] }));
    let saved: OfferedDestination | undefined;
    let old: ExperienceRegistration | undefined;

    const actions: Record<string, () => unknown> = {
      news: () => codes(add(news())),
      music: () => codes(add(music())),
      ids,
      calls: () => ({ ...calls }),
      retitle: () => title.set("Evening"),
      save: () => { saved = shell.destination("headlines"); },
      "press-saved": () => { saved!.open(); return [saved!.live(), saved!.render() === null]; },
      withdraw: () => allowed.set({}),
      "withdraw-tune": () => allowed.set({ guide: () => title() }),
      grant: () => allowed.set({ guide: () => title(), tune: () => count("tune") }),
      flicker: () => { const now = allowed(); allowed.set({}); allowed.set(now); },
      replace: () => { old = holds.news; const r = holds.news.replace(news({ title: "News two" })); if (r.ok) holds.news = r.value; return codes(r); },
      "old-unregister": () => [old!.unregister(), ids()],
      "press-unseen": () => { quiet.open(); return calls.unseen ?? 0; },
      "replace-news": () => codes(holds.news.replace(news())),
      "remove-news": () => holds.news.unregister(),
      "remove-music": () => holds.music.unregister(),
      "refused-replace": () => codes(holds.news.replace(news({ destinations: [destination({ id: "songs", title: "Mine", render: () => null })] }))),
      swap: () => {
        const r = shell.change({ remove: [holds.news], add: [news({ destinations: [destination({ id: "brief", title: "Brief", render: () => <Text>Brief page</Text> })] }), music()] });
        if (r.ok) for (const h of r.value) holds[h.id] = h;
        return [codes(r), ids()];
      },
      "half-swap": () => codes(shell.change({ remove: [holds.news], add: [music({ id: "other", destinations: [] }), { schema: 1, id: "Bad" }] })),
      mutate: () => {
        const mine = { schema: 1, id: "late", title: "Late", destinations: [{ id: "late", title: "Late", render: () => null }] };
        const r = codes(shell.change({ add: [mine] }));
        mine.destinations[0].id = "headlines"; mine.destinations.push(mine.destinations[0]);
        return [r, ids()];
      },
      invalid: () => [
        bad(null), bad([]), bad({ schema: 2, id: "a", title: "A" }), bad({ schema: 1, id: "A b", title: " " }),
        bad({ schema: 1, id: "a", title: "A", destination: [] }),
        bad({ schema: 1, id: "a", title: "A", destinations: [{ id: "x", title: "X", need: [], render: () => null }] }),
        bad({ schema: 1, id: "a", title: "A", destinations: [{ id: "x", title: "X" }] }),
        bad({ schema: 1, id: "a", title: "A", destinations: [{ id: "x", title: "X", render: () => null }, { id: "x", title: "Y", render: () => null }] }),
        bad({ schema: 1, id: "a", title: "A", themes: [{ id: "t", title: "T", options: { tokens: { gap: NaN } } }] }),
        bad({ get schema() { throw new Error("synthetic"); } }),
      ],
      capability: () => [
        bad({ schema: 1, id: "a", title: "A", capabilities: ["disk"] }),
        bad({ schema: 1, id: "a", title: "A", capabilities: ["constructor"] }),
        bad({ schema: 1, id: "a", title: "A", capabilities: ["guide"], components: [{ id: "x", slot: "header", wants: ["tune"], render: () => null }] }),
      ],
      collisions: () => [
        bad(music()), bad(music({ id: "copy", components: [], themes: [] })), bad(music({ id: "copy", destinations: [], themes: [] })),
        bad(music({ id: "copy", destinations: [], components: [] })),
        bad({ schema: 1, id: "a", title: "A", destinations: [{ id: "home", title: "Home", render: () => null }] }),
      ],
      limit: () => bad({ schema: 1, id: "a", title: "A", destinations: ["a", "b", "c", "d", "e"].map(id => ({ id, title: id, render: () => null })) }),
      undeclared: () => {
        let seen: unknown;
        // Reached around the types, as untyped code can.
        const r = shell.register(experience({ schema: 1, id: "sly", title: "Sly", capabilities: ["guide", "tune"],
          destinations: [destination({ id: "sly", title: "Sly", needs: ["guide"],
            render: context => { seen = ["guide", "tune", "notes", "constructor"].map(n => typeof (context.use as (n: string) => unknown)(n)); return null; } })] }));
        shell.destination("sly")!.render();
        return [codes(r), seen];
      },
      broken: () => codes(add(experience({ schema: 1, id: "faulty", title: "Faulty", destinations: [
        destination({ id: "boom", title: "Boom", render: () => { throw new Error("synthetic"); } }),
        destination({ id: "fine", title: "Fine", render: () => <Text>Fine page</Text> })] }))),
      theme: () => [shell.theme("ink")?.options ?? {}, shell.themes().length],
      "keep-saved": () => { saved = shell.destination("headlines"); return saved?.live(); },
      "arm-music": () => { armed = () => { armed = undefined; add(music()); holds.music.unregister(); add(music()); }; },
      "replace-later": () => { setTimeout(() => { actions.replace(); replaced.set(true); }, 5000); },
    };
    Object.assign(probe, { late: () => [codes(shell.register(news())), saved?.live() ?? null] });
    return <View>
      <View style={{ flexDirection: "row", flexWrap: "wrap" }}>
        {Object.entries(actions).map(([name, run]) =>
          <View testID={"do-" + name} accessible role="button" accessibilityLabel={name} focusable={false}
            style={{ width: 40, height: 24 }} onPress={() => { const value = run(); if (value !== undefined) show(value); }} />)}
      </View>
      <View testID="rail">
        <Each of={shell.destinations()} key={entry => entry}>
          {entry => <View style={{ height: 40 }}>
            <OfferButton testID={"open-" + entry().id} command={() => entry().open} label={() => entry().title} />
          </View>}
        </Each>
      </View>
      <View testID="header"><Each of={shell.components("header")} key={entry => entry}>{entry => <>{() => entry().render()}</>}</Each></View>
      <View testID="page">
        <Each of={[page()?.live() ? page() : undefined]} key={entry => entry}>
          {entry => { const current = entry(); return current ? <>{current.render()}</>
            : <View testID="fallback" focusable accessible role="button" accessibilityLabel="Fallback" style={{ height: 24 }} onPress={() => count("fallback")} />; }}
        </Each>
      </View>
    </View>;
  }
  const probe: { late?: () => unknown } = {};
  return <View style={{ flex: 1 }}>
    <Text testID="result">{result()}</Text>
    <Text>{inside()}</Text>
    {() => replaced() ? <Text testID="replaced">Replaced</Text> : null}
    <View testID="dispose" accessible role="button" accessibilityLabel="dispose" focusable={false} style={{ height: 24 }}
      onPress={() => { shown.set(false); show(probe.late!()); }} />
    {() => shown() ? <Shell /> : null}
  </View>;
}
mount(App);
