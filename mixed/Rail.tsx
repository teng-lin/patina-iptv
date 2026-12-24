import { computed, Image, nativeModule, Text, View } from "nsh";
import { destinationRows, openDestination } from "./Destinations";
import type { CatalogSources } from "./GuideServices";
import type { GuideHeaderFrame, RailFrame, RailRow } from "./native";

const { RailPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function railFrame(surface: number) {
  return RailPilot.frame(surface);
}

export function Rail(
  frame: RailFrame,
  open?: (id: string, rail: RailFrame) => void,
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
      {open && expanded ? destinationRows(frame, open) : null}
      <View style={{ flex: 1 }} />
      <View>{frame.rows.filter((item) => item.bottom).map(row)}</View>
    </View>
  );
}

/** A desktop rail with destination rows and their dialog. */
export function DesktopRail(props: {
  sources?: CatalogSources;
  frame: () => RailFrame;
  selection: () => string;
  guide: () => GuideHeaderFrame;
}) {
  const { open, dialog } = openDestination(
    props.frame,
    props.selection,
    props.guide,
    props.sources,
  );
  // Opening a page changes only the frame's ticket. Redrawing for that would
  // replace the pressed row, and focus could not return to it.
  let shown: RailFrame | undefined;
  let key = "";
  const drawn = computed(() => {
    const frame = props.frame();
    const next = JSON.stringify({ ...frame, destination: 0 });
    if (!shown || next !== key) shown = frame;
    key = next;
    return shown;
  });
  return (
    <View style={{ flex: 1 }}>
      {() => {
        props.selection(); // Redraw the rows when the installed modules change.
        return Rail(drawn(), open);
      }}
      {dialog}
    </View>
  );
}
