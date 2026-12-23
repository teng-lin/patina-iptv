// Only opened by pages.test.tsx, next to it. No bundle imports it.
import { finishSaves, holdSaves, rail } from "./desktop";
import { mount, signal, Text, View } from "nsh";
import type { Destination, DestinationFrame } from "../../DestinationSDK";
import type { GuideHeaderFrame } from "../../native";
import { DesktopRail } from "../../Rail";
import { fullView, installScreens, screenSelection } from "../../ScreenSlot";

const guide = signal({ mount: 1, version: 1, lineup: [], full: { active: true } } as unknown as GuideHeaderFrame);
const failing = signal(false);

const button = (id: string, press: () => void, label = id) => (
  <View testID={id} accessible role="button" accessibilityLabel={label} onPress={press}><Text>{label}</Text></View>
);
// An open page covers the window, so the test's own controls are on the page.
const render = ({ items, title, open, focusable }: DestinationFrame) => (
  <View>
    <View testID="next" accessible role="button" accessibilityLabel="next" {...focusable!("next")} onPress={() => open!(title === "Songs" ? "channels" : "songs")}><Text>Next from {title}</Text></View>
    <View testID="next-gone" accessible role="button" accessibilityLabel="next-gone" onPress={() => open!("gone")}><Text>Gone</Text></View>
    {button("native-back", () => rail.set({ ...rail(), destination: 0 }))}
    {button("native-cover", () => rail.set({ ...rail(), version: rail().version + 1, destination: 0 }))}
    {items.map((item) => button("star", item.toggle, (item.favorite ? "Starred " : "Not starred ") + item.title))}
    {button("hold-saves", holdSaves)}
    {button("finish-saves", () => finishSaves())}
    {button("reinstall", install)}
    {button("fail-guide", () => failing.set(true))}
  </View>
);
const songs: Destination = { id: "songs", title: "Songs", items: [{ id: "a", title: "Amber", subtitle: "", url: "https://media.invalid/a" }], render };
const channels: Destination = { id: "channels", title: "Channels", source: "lineup", items: [], render };
function install() {
  installScreens({
    api: 6,
    destinations: { songs, channels },
    lineup: () => {
      if (failing()) throw new Error("synthetic");
      return <Text testID="plugin-guide">Plugin guide</Text>;
    },
  });
}
install();

mount(() => {
  const selection = screenSelection(); // One for the host, as in Lab.tsx.
  return (
    <View style={{ flex: 1 }}>
      <View style={{ height: 300 }}><DesktopRail frame={rail} selection={selection} guide={guide} /></View>
      {() => fullView("guide", (draw) => draw({} as Parameters<typeof draw>[0]))}
    </View>
  );
});
