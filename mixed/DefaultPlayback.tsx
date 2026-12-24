import { Image, Text, View, type JSX } from "nsh";

export interface DefaultPlayBarButton {
  id: string;
  title: string;
  onPress: () => void;
  width: number;
  iconMarkup: string;
  textLabel?: string | null;
  opacity: number;
  borderColor: string;
  background: string;
  selected: boolean;
  disabled: boolean;
  busy: boolean;
  pressed?: boolean | null;
  expanded?: boolean | null;
  hasPopup: boolean;
  description?: string | null;
}

export type DefaultPlayBarItem = DefaultPlayBarButton | { volume: JSX.Element };
type Group = readonly DefaultPlayBarItem[];

export interface DefaultPlayBarProps {
  buttonSize: number;
  buttonGap: number;
  groupGap: number;
  textSize: number;
  leadingWidth: number;
  trailingWidth: number;
  groups: readonly [adjust: Group, browse: Group, transport: Group, program: Group, view: Group];
}

export function DefaultPlayBar(panel: DefaultPlayBarProps) {
  const button = (item: DefaultPlayBarItem) => "volume" in item ? item.volume : (
    <View testID={item.id} accessible role="button"
      accessibilityLabel={item.title} accessibilityDescription={item.description ?? undefined}
      accessibilityState={{ selected: item.selected, busy: item.busy, pressed: item.pressed ?? undefined,
        expanded: item.expanded ?? undefined, hasPopup: item.hasPopup }}
      disabled={item.disabled} onPress={item.onPress}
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
  const group = (g: Group) => <View style={{ flexDirection: "row", alignItems: "center", flexShrink: 0, gap: panel.buttonGap }}>{g.map(button)}</View>;
  const side = (a: Group, b: Group, minWidth: number, trailing: boolean) => (
    <View style={{ flex: 1, minWidth, flexDirection: "row", alignItems: "center",
      justifyContent: trailing ? "flex-end" : "flex-start" }}>
      {group(a)}
      {a.length && b.length ? <View style={{ width: panel.groupGap, flexShrink: 0 }} /> : null}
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

export interface DefaultPlayBarHeaderProps {
  channel: string;
  separator: boolean;
  title: string;
  next?: string | null;
  status?: string | null;
  statusBackground: string;
  pausedVerification?: string | null;
  resolution?: string | null;
  fps?: string | null;
  titleSize: number;
  detailSize: number;
  badgeSize: number;
  secondaryColor: string;
  badgeBackground: string;
}

export function DefaultPlayBarHeader(header: DefaultPlayBarHeaderProps) {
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
