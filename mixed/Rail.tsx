import { Image, nativeModule, Text, View } from "nsh";
import { destinationRows } from "./Destinations";
import type { GuideHeaderFrame, RailFrame, RailRow } from "./native";

const { RailPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function railFrame(surface: number) {
  return RailPilot.frame(surface);
}

export function Rail(
  frame: RailFrame,
  selection = "",
  guide?: () => GuideHeaderFrame,
) {
  if (!frame.mount) return null;
  const {
    surface,
    mount,
    version,
    expanded,
    gap,
    margin,
    padding,
    radius,
    iconSize,
    textSize,
    fontFamily,
  } = frame;
  const row = ({
    action,
    label,
    icon,
    selected,
    color,
    background,
    height,
    sideMargin,
  }: RailRow) => (
    <View
      accessible
      role="tab"
      accessibilityLabel={label}
      accessibilityState={{ selected }}
      onPress={() => RailPilot.press({ surface, mount, version, action })}
      style={{
        height,
        marginHorizontal: sideMargin,
        marginVertical: margin,
        paddingHorizontal: padding,
        flexDirection: "row",
        alignItems: "center",
        gap,
        borderRadius: radius,
        backgroundColor: background,
        overflow: "hidden",
      }}
    >
      <Image
        src={icon}
        style={{
          width: iconSize,
          height: iconSize,
          flexShrink: 0,
          tintColor: color,
        }}
      />
      <Text
        accessibilityElementsHidden={!expanded}
        style={{
          color,
          fontSize: textSize,
          fontFamily,
          numberOfLines: 1,
          textOverflow: "ellipsis",
          flex: 1,
          opacity: expanded ? 1 : 0,
        }}
      >
        {label}
      </Text>
    </View>
  );
  return (
    <View testID="tsx-navigation-rail" style={{ flex: 1 }}>
      <View>{frame.rows.filter((item) => !item.bottom).map(row)}</View>
      {selection && guide && expanded ? destinationRows(frame, guide) : null}
      <View style={{ flex: 1 }} />
      <View>{frame.rows.filter((item) => item.bottom).map(row)}</View>
    </View>
  );
}
