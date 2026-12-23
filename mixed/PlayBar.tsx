import { Image, Text, View, nativeModule } from "nsh";
import type { PlayBarHeaderFrame, PlayBarFrame, PlayBarGroup, PlayBarItem } from "./native";

const { PlayBarPilot, NativePlayBarVolume } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function PlayBar(panel: PlayBarFrame) {
  if (!panel.open) return null;
  const send = (action: number) => PlayBarPilot.send({
    surface: panel.surface, mount: panel.mount, version: panel.version, action,
  });
  const button = (item: PlayBarItem) => item.volume ? (
    <NativePlayBarVolume surface={panel.surface} mount={panel.mount} />
  ) : (
    <View testID={item.id} accessible role="button"
      accessibilityLabel={item.title} accessibilityDescription={item.description ?? undefined}
      accessibilityState={{ selected: item.selected, busy: item.busy, pressed: item.pressed ?? undefined,
        expanded: item.expanded ?? undefined, hasPopup: item.hasPopup }}
      disabled={item.disabled} onPress={() => send(item.action)}
      class="hover:bg-[#FFFFFF42]"
      style={{ width: item.width, height: panel.buttonSize, flexShrink: 0,
        borderRadius: panel.buttonSize / 2, borderWidth: 2, borderColor: item.borderColor,
        backgroundColor: item.background, alignItems: "center", justifyContent: "center" }}>
      {item.textLabel ? <Text testID={item.id === "play-bar-record" ? "bar-record-end" : "play-bar-live-games-label"} accessible={false}
        style={{ fontFamily: "Roboto, sans-serif", fontSize: panel.textSize, color: "#FFFFFF", numberOfLines: 1 }}>{item.textLabel}</Text>
        : <Image accessible={false} src={`data:image/svg+xml,${encodeURIComponent(item.iconMarkup)}`}
          style={{ width: panel.buttonSize * 0.55, height: panel.buttonSize * 0.55, opacity: item.opacity }} />}
    </View>
  );
  const group = (g: PlayBarGroup) => <View style={{ flexDirection: "row", alignItems: "center", flexShrink: 0, gap: panel.buttonGap }}>{g.items.map(button)}</View>;
  const side = (a: PlayBarGroup, b: PlayBarGroup, minWidth: number, trailing: boolean) => (
    <View style={{ flex: 1, minWidth, flexDirection: "row", alignItems: "center",
      justifyContent: trailing ? "flex-end" : "flex-start" }}>
      {group(a)}
      {a.items.length && b.items.length ? <View style={{ width: panel.groupGap, flexShrink: 0 }} /> : null}
      {group(b)}
    </View>
  );
  const [adjust, browse, transport, program, view] = panel.groups;
  return <View testID="tsx-play-bar" style={{ width: "100%", flexDirection: "row", alignItems: "center", gap: panel.groupGap }}>
    {side(adjust, browse, panel.leadingWidth, false)}
    {group(transport)}
    {side(program, view, panel.trailingWidth, true)}
  </View>;
}

export function playBarHeader(header: PlayBarHeaderFrame) {
  const detail = { fontSize: header.detailSize, color: header.secondaryColor, numberOfLines: 1 };
  const badge = (label: string | null | undefined, background: string) => label ? (
    <Text style={{ flexShrink: 0, paddingHorizontal: 5, paddingVertical: 1, borderRadius: 6,
      fontSize: header.badgeSize, fontWeight: "700", color: "#FFFFFF", backgroundColor: background }}>
      {label}
    </Text>
  ) : null;
  return (
    <View testID="tsx-play-bar-header" style={{ flexDirection: "row", alignItems: "center",
      gap: 8, paddingHorizontal: 4, paddingVertical: 1 }}>
      <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: 6 }}>
        {header.channel ? <Text testID="bar-channel-name"
          style={{ ...detail, flexShrink: 2, minWidth: 0, maxWidth: "35%" }}>{header.channel}</Text> : null}
        {header.separator ? <Text style={{ ...detail, flexShrink: 0 }}>·</Text> : null}
        <Text testID="bar-title" accessibilityLabel={header.title}
          style={{ minWidth: 0, flexShrink: 1, fontFamily: "Roboto, sans-serif",
            numberOfLines: 1, fontSize: header.titleSize, fontWeight: "700", color: "#FFFFFF" }}>
          {header.title}
        </Text>
        {badge(header.status, header.statusBackground)}
        {badge(header.pausedVerification, header.badgeBackground)}
        {badge(header.resolution, header.badgeBackground)}
        {header.fps ? <Text style={{ flexShrink: 0, fontSize: header.badgeSize, color: header.secondaryColor }}>{header.fps}</Text> : null}
      </View>
      {header.next ? <Text testID="bar-next" role="text"
        style={{ ...detail, flexShrink: 1, minWidth: 0, maxWidth: "28%", textAlign: "right" }}>{header.next}</Text> : null}
    </View>
  );
}
