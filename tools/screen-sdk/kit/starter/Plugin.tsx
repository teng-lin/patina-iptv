import { Scroll, Text, View } from "nsh";
import { ChannelTile, createGuide, createGuideInput, createTheme, revealRow, type Guide } from "patina-sdk";

export const api = 5;

// Older API 5 hosts supply one immutable frame per render.
export const views = {
  guide(snapshot: Guide) {
    return mountedGuide(() => snapshot);
  },
};

export function mountedGuide(read: () => Guide) {
  const guide = createGuide(read);
  const theme = createTheme(() => read().theme);
  const input = createGuideInput(read);
  // The host offers up to nine positions. Keep the slots stable across updates.
  const anchors = Array.from({ length: 9 }, (_, i) =>
    revealRow(() => !guide.covered() && guide.row(i).focused()));
  const rows = anchors.map((anchor, index) => {
    const slot = guide.row(index);
    const label = () => [slot.playing() ? "Playing" : "", slot.channel(), slot.title()]
      .filter(Boolean).join(" · ");
    return () => !guide.covered() && slot.visible() ? (
      <View ref={anchor.ref} onLayout={anchor.onLayout}
        style={{ height: theme().target + 12, flexShrink: 0, marginBottom: theme().gap }}>
        <ChannelTile theme={theme} command={slot.select} label={label}
          focused={slot.keyFocused} playing={slot.playing} testID={"station-" + index} />
      </View>
    ) : null;
  });
  return (
    <View style={{ flex: 1, backgroundColor: theme().background, padding: theme().inset }}>
      <Text style={{ color: theme().accent, fontSize: theme().titleSize }}>
        {() => guide.covered() ? "" : "Guide  " + guide.time()}
      </Text>
      <Text style={{ color: theme().text }}>
        {() => !guide.covered() && !guide.count() ? read().emptyMessage : ""}
      </Text>
      <Scroll style={{ flex: 1 }} scrollable={input.scrollable()}
        onLayout={() => anchors[guide.focusIndex()]?.onLayout()}>
        <View onWheel={input.wheel()}>{rows}</View>
      </Scroll>
    </View>
  );
}
