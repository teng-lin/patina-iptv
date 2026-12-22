import { Image, Text, View, nativeModule } from "nsh";
import type { PlayBarFrame, PlayBarGroup, PlayBarItem } from "./native";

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
      {item.textLabel ? <Text testID="play-bar-live-games-label" accessible={false}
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
