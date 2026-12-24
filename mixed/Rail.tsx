import { computed, nativeModule, View } from "nsh";
import { presentation } from "./Presentation";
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
  }: RailRow) =>
    presentation().DefaultRailItem({
      label,
      icon,
      selected,
      color,
      background,
      height,
      sideMargin,
      expanded,
      gap,
      margin,
      padding,
      radius,
      iconSize,
      textSize,
      fontFamily,
      onPress: () => RailPilot.press({ surface, mount, version, action }),
    });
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
