import { computed, Scroll, signal, Text, View } from "nsh";
import {
  Button, Card, ChannelTile, createGuide, createTheme, revealRow,
  TimelineRow, TimelineRuler, type Guide,
} from "patina-sdk";

export const api = 5;
export const views = {
  guide(snapshot: Guide) {
    return mountedGuide(() => snapshot);
  },
};

export function mountedGuide(read: () => Guide) {
  const guide = createGuide(read);
  const compact = signal(true);
  const theme = createTheme(() => read().theme, () => ({
    mode: "extend",
    tokens: compact() ? { bodySize: 14, titleSize: 18, inset: 10, gap: 6 }
      : { bodySize: 18, titleSize: 26, inset: 20, target: 56 },
  }));
  const scale = { theme, compact, time: guide.time };
  const width = () => compact() ? 142 : 240;
  const current = () => guide.row(guide.focusIndex());
  // Playground names include a unique station number. Never pin a window index.
  const pinned = signal("Summit 3");
  const isPinned = () => !!pinned() && pinned() === current().channel();
  const pin = computed(() => {
    const frame = read();
    const name = current().channel();
    if (frame.covered || !name) return;
    return () => {
      if (read() === frame) pinned.set(pinned() === name ? "" : name);
    };
  });
  const line = { numberOfLines: 1, textOverflow: "ellipsis" } as const;
  const anchors = Array.from({ length: 9 }, (_, i) =>
    revealRow(() => !guide.covered() && guide.row(i).focused()));
  const rows = anchors.map((anchor, i) => {
    const slot = guide.row(i);
    const selected = () => !!pinned() && pinned() === slot.channel();
    const label = () => [
      slot.playing() ? "Playing" : "", selected() ? "Pinned" : "",
      slot.channel(), slot.title(), slot.nextTitle() && "Next " + slot.nextTitle(),
    ].filter(Boolean).join(", ");
    return () => slot.visible() ? (
      <View ref={anchor.ref} onLayout={anchor.onLayout} style={{
        flexDirection: "row", flexShrink: 0, height: compact() ? 52 : 68, gap: theme().gap,
      }}>
        <View style={{ width: width() }}>
          <ChannelTile testID={"gallery-tile-" + i} theme={theme}
            command={slot.select} focused={slot.keyFocused} playing={slot.playing}
            selected={selected} label={label}>
            <View style={{ flex: 1, justifyContent: "center", paddingHorizontal: theme().gap }}>
              <Text style={{ fontSize: theme().bodySize, color: slot.select() ? theme().text : theme().muted,
                fontWeight: "600", numberOfLines: 2 }}>{slot.channel}</Text>
            </View>
          </ChannelTile>
        </View>
        <TimelineRow {...scale} testID={"gallery-time-" + i} row={() => read().rows[i]} />
      </View>
    ) : null;
  });

  return (
    <View testID="gallery" onLayout={({ bounds }) => compact.set(bounds.size.width < 740)}
      style={{ flex: 1, padding: theme().inset, gap: theme().gap, backgroundColor: theme().background }}>
      {() => guide.covered() ? (
        <Text style={{ color: theme().text }}>Guide covered</Text>
      ) : !guide.count() ? (
        <View style={{ gap: theme().gap }}>
          <Text style={{ color: theme().text }}>{() => read().emptyMessage}</Text>
          <View style={{ height: theme().target }}>
            <Button theme={theme} testID="gallery-restore" label={() => read().emptyAction.label}
              command={() => read().emptyAction.run} />
          </View>
        </View>
      ) : (
        <View style={{ flex: 1, gap: theme().gap }}>
          <Text style={{ ...line, fontSize: theme().bodySize, color: theme().muted }}>
            {() => "Focus · " + current().channel() + "   /   Playing · " +
              (read().rows.find(row => row.playing)?.channel ??
                (read().preview.playing ? "Off page" : "None"))}
          </Text>
          <View style={{ height: compact() ? 68 : 88 }}>
            <Card testID="gallery-card" theme={theme} command={() => current().menu()}
              label={() => [current().title() || "Schedule unavailable",
                current().nextTitle(), current().menu() ? "Options" : ""].filter(Boolean).join(", ")}>
              <View style={{ flex: 1, paddingHorizontal: theme().inset, justifyContent: "center" }}>
                <Text style={{ ...line, color: theme().text, fontSize: theme().titleSize, fontWeight: "700" }}>
                  {() => current().title() || "Schedule unavailable"}
                </Text>
                <Text style={{ ...line, color: theme().muted, fontSize: theme().bodySize }}>
                  {() => current().menu() ? "Options   /   Next · " + (current().nextTitle() || "—") : ""}
                </Text>
              </View>
            </Card>
          </View>
          <View style={{ flexDirection: "row", gap: theme().gap, height: theme().target }}>
            <View style={{ flex: 1 }}>
              <Button theme={theme} testID="gallery-pin" command={pin} selected={isPinned}
                label={() => isPinned() ? "Unpin" : "Pin channel"} />
            </View>
            <View style={{ flex: 1 }}>
              <Button theme={theme} testID="gallery-now" command={() => read().now.run}
                label={() => read().now.label} />
            </View>
          </View>
          <View style={{ flexDirection: "row", gap: theme().gap }}>
            <Text style={{ width: width(), color: theme().muted, fontSize: theme().bodySize }}>
              Channels
            </Text>
            <TimelineRuler {...scale} testID="gallery-ruler" />
          </View>
          <Scroll style={{ flex: 1 }} onLayout={() => anchors[guide.focusIndex()]?.onLayout()}>
            {rows}
          </Scroll>
        </View>
      )}
    </View>
  );
}
