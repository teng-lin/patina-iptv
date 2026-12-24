import "./desktop";
import { mount, signal, Text, View } from "nsh";
import { liveView } from "../../FullViews";
import { installScreens } from "../../ScreenSlot";
import type { Guide } from "../../ViewSDK";
import type { GuideHeaderFrame } from "../../native";

function frame(version: number, covered = false): GuideHeaderFrame {
  return {
    surface: 0, mount: 1, version, channelName: version === 1 ? "Garden" : "Meadow",
    lineup: [{ channel: "Garden", title: "Seeds", next: {}, airings: [], select: 7 }],
    lineupNext: {}, full: { active: true, covered, state: "ready" },
  } as unknown as GuideHeaderFrame;
}

const source = signal(frame(1));
const alive = signal(true);
const result = signal("none");
const inspect = signal("");
let mounts = 0;
let reader: (() => Guide) | undefined;
let heldReader: (() => Guide) | undefined;
let held: (() => void) | undefined;
let mode = "mount";

const button = (id: string, onPress: () => void) => (
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={onPress}><Text>{id}</Text></View>
);
function mountedGuide(read: () => Guide) {
  reader = read;
  const count = ++mounts;
  if (mode === "decline") return null;
  if (mode === "throw") throw new Error("synthetic mount failure");
  return <View><Text>{() => "Mounted " + count + " " + read().channel}</Text></View>;
}
function install() {
  installScreens({
    api: 5,
    views: { guide: (guide: Guide) => <Text>{"Snapshot " + guide.channel}</Text> },
    mountedGuide,
  });
}
install();

mount(() => <View style={{ flex: 1 }}>
  {button("capture", () => { heldReader = reader; held = reader?.().rows[0]?.select; })}
  {button("replay", () => held?.())}
  {button("fresh", () => reader?.().rows[0]?.select?.())}
  {button("advance", () => source.set(frame(2)))}
  {button("cover", () => source.set(frame(3, true)))}
  {button("reinstall", install)}
  {button("unmount", () => alive.set(false))}
  {button("decline", () => { mode = "decline"; install(); })}
  {button("throw", () => { mode = "throw"; install(); })}
  {button("inspect-retired", () => inspect.set("Held rows " + heldReader?.().rows.length))}
  <Text>{() => "Result " + result()}</Text>
  <Text>{inspect}</Text>
  {() => alive() ? liveView(source, (f, action) => result.set(f.version + ":" + action)) : null}
</View>);
