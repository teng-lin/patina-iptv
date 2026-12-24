// Spends the whole reload budget of one engine through the real reloader.
import "./desktop";
import { mount, signal, Text, View } from "nsh";
import { liveView } from "./FullViews";
import { MAX_RELOADS, pluginReloader } from "./PluginReload";
import { screenSelection } from "./ScreenSlot";
import { installPlugin } from "./SportsSlot";
import * as host from "./model";
import * as cinema from "./Cinema.js";
import * as uhf from "./Uhf.js";

const fail = (): never => { throw new Error("synthetic draw failure"); };
const builds: Record<string, () => unknown> = {
  cinema: () => cinema,
  uhf: () => uhf,
  broken: () => ({ api: 5, views: { guide: fail }, mountedGuide: fail }),
  refused: () => ({ api: 4, screens: {} }),
  offline: () => { throw new Error("synthetic load failure"); },
};
const asked = signal(0);
const last = signal("");
let offer: (id: string) => void = () => {};
let playerMounts = 0;

await import("./Plugin");
await Promise.resolve();
installPlugin(cinema);
void pluginReloader({
  load: (build) => new Promise((resolve, reject) => {
    asked.set(build);
    offer = (id) => { try { resolve(builds[id]!()); } catch (error) { reject(error); } };
  }),
  install: installPlugin,
  report: (build, outcome) => last.set(`${build} ${outcome}`),
}, cinema)();

const Player = () => <Text>{`Player ${++playerMounts}`}</Text>;
mount(() => {
  screenSelection();
  return <View style={{ flex: 1 }}>
    <Player />
    <Text testID="budget">{String(MAX_RELOADS)}</Text>
    <Text testID="asked">{() => "asked " + asked()}</Text>
    <Text testID="last">{() => "last " + last()}</Text>
    {Object.keys(builds).map((id) => <View testID={"offer-" + id} onPress={() => offer(id)}><Text>{id}</Text></View>)}
    <View style={{ height: 720 }}>{() => liveView(host.guide, host.dispatch)}</View>
  </View>;
});
