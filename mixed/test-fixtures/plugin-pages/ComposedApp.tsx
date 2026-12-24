// SDK experiences on the real rail, page and slot modules. The SDK copy comes from test-plugin-pages.py.
import { rail } from "./desktop";
import { mount, signal, Text, View } from "nsh";
import type { CatalogFrame, GuideHeaderFrame, RailCommand } from "../../native";
import { DesktopRail } from "../../Rail";
import { fullView, installScreens, palette, screenSelection } from "../../ScreenSlot";
import { channelPages, defineExperience, OfferButton, type Command, type PageServices, type Theme } from "./patina-sdk";

const row = { state: "title", nextTitle: "", preview: 0, record: 0 };
const catalog = signal({ surface: 0, mount: 3, version: 1, visible: true, group: "Local", groups: [],
  rows: [{ ...row, channel: "Garden", title: "Seeds", tune: 7 }], previous: 0, next: 0, back: 0 } as unknown as CatalogFrame);
const sent = signal("");
Object.assign((globalThis as any).patinaDesktop, {
  CatalogPilot: { send: ({ version, action }: RailCommand) => sent.set(sent() + `[${version}:${action}]`) },
});

const inside = signal("");
const colors = signal({ background: "#101820", text: "#ffffff", muted: "#bdd3ec", accent: "#74e4c4" });
const guidePalette = { background: "#201008", text: "#fff4e0", muted: "#d8c0a0", accent: "#ffb040" };
let saved: Command | undefined;
let savedOpen: ((id: string) => boolean) | undefined;
let live: (() => boolean) | undefined;
let bodies = 0;
const failing = signal(false);

const press = (id: string, run: () => void) =>
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={run} style={{ height: 24 }}><Text>{id}</Text></View>;
const { component, destination, experience } = defineExperience<PageServices>();

// Two pages and a shared header, written once against the theme.
function build(theme: () => Theme) {
  return experience({
    schema: 1, id: "press", title: "Press", capabilities: ["channels", "open", "focusable"],
    destinations: [
      destination({ id: "desk", title: "Desk", needs: ["channels"], wants: ["open", "focusable"], render: ctx => {
        const mine = ++bodies;
        live ??= ctx.live;
        savedOpen ??= ctx.use("open");
        const spot = ctx.use("focusable")?.("more");
        const first = () => ctx.use("channels")?.()?.rows[0];
        return <View>
          <Text testID="first">{() => first() ? first()!.channel + " " + first()!.title : "Withdrawn"}</Text>
          <Text>{"Body " + mine}</Text>
          <View style={{ height: 48 }}><OfferButton testID="watch" label={() => "Watch"} command={() => first()?.tune} /></View>
          <View testID="more" focusable accessible role="button" accessibilityLabel="More" ref={spot?.ref}
            onFocus={() => { spot?.onFocus(); inside.set("more " + mine); }} onBlur={() => inside.set("")}
            onPress={() => ctx.use("open")?.("brief")} style={{ height: 24 }} />
          {() => { if (failing()) throw new Error("synthetic"); return null; }}
          {press("save", () => { saved = first()?.tune; })}
          {press("update", () => catalog.set({ ...catalog(), version: catalog().version + 1,
            rows: [{ ...catalog().rows[0]!, title: "Edition " + catalog().version }] }))}
          {press("withdraw", () => catalog.set({ ...catalog(), visible: false }))}
          {press("fail", () => failing.set(true))}
          {press("recolor", () => colors.set({ background: "#ffffff", text: "#101010", muted: "#454545", accent: "#003366" }))}
          {press("reinstall", () => install())}
          {press("cover", () => rail.set({ ...rail(), version: rail().version + 1, destination: 0 }))}
          {press("replay", replay)}
        </View>;
      } }),
      destination({ id: "brief", title: "Brief", render: () =>
        <View testID="brief" style={{ height: 24, backgroundColor: theme().surface }}><Text>Brief page</Text></View> }),
    ],
    components: [component({ id: "band", slot: "band", render: () =>
      <View testID="band" style={{ height: 8, backgroundColor: theme().accent }} /> })],
  });
}
const broken = (theme: () => Theme) => ({ ...build(theme), components: [component({ id: "band", slot: "band",
  render: () => { throw new Error("synthetic"); } })] });

const replay = () => saved?.();
let options: Parameters<typeof channelPages>[1] = { tune: true, header: "band" };
let make = build;
let guide = false;
const install = () => installScreens({
  api: 5, views: guide ? { guide: () => <Text>Package guide</Text> } : {},
  channelDestinations: channelPages(make, options),
});
install();

mount(() => {
  const selection = screenSelection(colors);
  const again = (change: () => void) => () => { change(); install(); };
  return <View style={{ flex: 1 }}>
    <Text testID="log">{() => JSON.stringify({ sent: sent(), inside: inside() })}</Text>
    <View style={{ height: 200 }}><DesktopRail frame={rail} selection={selection}
      guide={() => ({ surface: 0 } as GuideHeaderFrame)}
      sources={{ channels: catalog, media: () => { throw Error("Unexpected media access"); } }} /></View>
    <Text testID="selected">{selection}</Text>
    {() => fullView("guide", draw => draw({} as Parameters<typeof draw>[0])) ?? <Text>Built-in guide</Text>}
    <View testID="host" style={{ height: 8, backgroundColor: palette.background }} />
    {press("with-guide", again(() => { guide = true; options = { ...options, palette: guidePalette }; }))}
    {press("dim-colors", again(() => { options = { ...options, palette: { ...guidePalette, text: "#201008" } }; }))}
    {press("broken-band", again(() => { make = broken; }))}
    {press("remove", () => installScreens({ api: 0 }))}
    {press("replay-kept", () => { saved?.(); if (savedOpen?.("brief")) sent.set(sent() + "[opened]"); sent.set(sent() + (live!() ? "[live]" : "[retired]")); })}
  </View>;
});
