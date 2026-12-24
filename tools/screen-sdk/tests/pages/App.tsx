import { mount, signal, Text, View } from "nsh";
import { channelPages, defineExperience, type ChannelPagesOptions, type Destination, type DestinationFrame,
  type Experience, type PageServices, type Theme } from "patina-sdk";

const { component, destination, experience } = defineExperience<PageServices>();
let bodies = 0;
function build(theme: () => Theme): Experience<PageServices> {
  return experience({ schema: 1, id: "press", title: "Press", capabilities: ["channels"],
    destinations: [
      destination({ id: "desk", title: "Desk", wants: ["channels"], render: ctx => {
        const mine = ++bodies;
        return <View><Text>{"Body " + mine}</Text>
          <Text>{() => ctx.use("channels")?.()?.group ?? "No catalog"}</Text>
          <View testID="accent" style={{ height: 8, backgroundColor: theme().accent }} /></View>;
      } }),
      destination({ id: "boom", title: "Boom", render: () => { throw new Error("synthetic"); } }),
    ],
    components: [component({ id: "band", slot: "band", render: () => <Text testID="band">Band</Text> })],
  });
}
const many = (count: number) => (): Experience<PageServices> => ({ schema: 1, id: "many", title: "Many",
  destinations: Array.from({ length: count }, (_, i) => ({ id: "p" + i, title: "Page", render: () => null })) });

mount(() => {
  const result = signal("ready");
  const group = signal<string | undefined>("Local");
  const colors = signal({ background: "#101820", text: "#ffffff", muted: "#bdd3ec", accent: "#74e4c4" });
  const drawn = signal<(() => unknown) | undefined>(undefined);
  const frame = (): DestinationFrame => ({ title: "Desk", theme: colors(), items: [], favoritesOnly: false, filter: () => {},
    channels: group() === undefined ? undefined : { group: group()!, groups: [], rows: [] } });
  const shown = (options: ChannelPagesOptions, draw: (page: Destination) => unknown) => () => {
    const page = channelPages(build, options).desk!;
    drawn.set(() => draw(page));
  };
  const refusal = (make: () => unknown) => { try { make(); return "accepted"; } catch (error) { return (error as Error).message.split(":")[0]; } };
  const tokens = { accent: "#ffaa00" };
  const actions: Record<string, () => void> = {
    shape: () => result.set(JSON.stringify(Object.values(channelPages(build)).map(({ id, title, source, tune, items, theme }) =>
      [id, title, source, tune, items.length, theme ?? null]))),
    refused: () => result.set(JSON.stringify([refusal(() => channelPages(many(4))), refusal(() => channelPages(many(5))),
      refusal(() => channelPages(() => ({ ...build(() => ({}) as Theme), id: "Bad id" }))),
      refusal(() => channelPages(() => ({ ...build(() => ({}) as Theme), capabilities: ["disk" as "channels"] }))),
      refusal(() => channelPages(build).boom!.mounted!(frame))])),
    mounted: shown({}, page => page.mounted!(frame)),
    older: shown({}, page => page.render(frame())),
    header: shown({ header: "band" }, page => page.mounted!(frame)),
    extend: shown({ theme: { mode: "extend", tokens } }, page => page.mounted!(frame)),
    edited: () => {
      const page = channelPages(build, { theme: { mode: "extend", tokens } }).desk!;
      tokens.accent = "#00ff00";
      drawn.set(() => page.mounted!(frame));
    },
    group: () => group.set("Sport"),
    withdraw: () => group.set(undefined),
    recolor: () => colors.set({ background: "#ffffff", text: "#101010", muted: "#454545", accent: "#003366" }),
  };
  return <View style={{ flex: 1 }}>
    {Object.entries(actions).map(([id, run]) => <View testID={id} accessible role="button" accessibilityLabel={id} style={{ height: 20 }} onPress={run} />)}
    <Text testID="result">{result()}</Text>
    <View style={{ height: 300 }}>{() => drawn()?.() as never}</View>
  </View>;
});
