import "./desktop";
import { mount, signal, Text, View } from "nsh";
import { liveView } from "../../FullViews";
import { installScreens } from "../../ScreenSlot";
import type { GuideHeaderFrame } from "../../native";
import { createGuideWindow, GuideMoveButton, VirtualGuide, type Guide, type GuideMove } from "./patina-sdk";

// Stands in for native: action codes mean something only with the stamp of the
// frame that offered them, and a move changes the stamp. 40 channels.
const TOTAL = 40;
const restricted = new Set([13, 14]);
const row = signal(0);
const version = signal(1);
const covered = signal(false);
const log = signal<readonly string[]>([]);
const UP = 101, DOWN = 102, PAGE_UP = 103, PAGE_DOWN = 104;

function frame(): GuideHeaderFrame {
  const at = row(), open = !covered();
  const first = Math.max(0, Math.min(at - 4, TOTAL - 9));
  const up = open && at > 0, down = open && at + 1 < TOTAL;
  return {
    surface: 0, mount: 1, version: version(), visible: true, channelName: "", lineupKeys: true, lineupNext: {},
    lineup: Array.from({ length: 9 }, (_, i) => first + i).filter((r) => r === at || !restricted.has(r)).map((r) => ({
      rowKey: open ? "token-" + r : "", channel: "Channel " + r, title: "Show", timeSpan: "", state: "title",
      live: true, focused: r === at, next: {}, airings: [], select: open ? r + 1 : 0, menu: 0,
    })),
    full: {
      active: true, covered: covered(), columnsOpen: false, state: "ready",
      rowUp: up ? UP : 0, rowDown: down ? DOWN : 0, rowsUp: up ? PAGE_UP : 0, rowsDown: down ? PAGE_DOWN : 0,
    },
  } as unknown as GuideHeaderFrame;
}
function dispatch(f: GuideHeaderFrame, action: number) {
  if (f.version !== version() || covered()) return log.set([...log(), "refused"]);
  const step = ({ [UP]: -1, [DOWN]: 1, [PAGE_UP]: -9, [PAGE_DOWN]: 9 } as Record<number, number>)[action];
  if (step === undefined) return log.set([...log(), "tune " + (action - 1)]);
  log.set([...log(), "move " + step]);
  row.set(Math.max(0, Math.min(TOTAL - 1, row() + step)));
  version.set(version() + 1);
}

function snapshot(guide: Guide) {
  return <Text>{"Snapshot of " + guide.rows.length}</Text>;
}
let held: (() => void) | undefined;
function walkingGuide(read: () => Guide) {
  const page = createGuideWindow(read);
  const control = (id: string, move: GuideMove) => <View style={{ width: 80, height: 24 }}>
    <GuideMoveButton window={page} move={move} label={() => id} testID={id}><Text>{id}</Text></GuideMoveButton>
  </View>;
  return <View>
    {control("up", "rowUp")}{control("down", "rowDown")}{control("page-up", "pageUp")}{control("page-down", "pageDown")}
    <View testID="hold" accessible role="button" accessibilityLabel="hold" onPress={() => { held = page.pageDown(); }}><Text>hold</Text></View>
    <View testID="viewport" style={{ height: 192 }}>
      <VirtualGuide source={page.source} rowHeight={60} rowGap={4}
        renderRow={(slot) => <Text>{() => (slot.focused() ? "> " : "") + slot.channel()}</Text>} />
    </View>
  </View>;
}
const button = (id: string, onPress: () => void) => (
  <View testID={id} accessible role="button" accessibilityLabel={id} onPress={onPress}><Text>{id}</Text></View>
);
installScreens({ api: 5, views: { guide: snapshot } });

mount(() => <View style={{ flex: 1 }}>
  {button("opt-in", () => installScreens({ api: 5, views: { guide: snapshot }, mountedGuide: walkingGuide }))}
  {button("opt-out", () => installScreens({ api: 5, views: { guide: snapshot } }))}
  {button("cover", () => { covered.set(!covered()); version.set(version() + 1); })}
  {button("replay", () => held?.())}
  <Text>{() => "Log " + log().join(",")}</Text>
  {liveView(frame, dispatch)}
</View>);
