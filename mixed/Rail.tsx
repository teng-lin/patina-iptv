import { computed, type JSX, nativeModule, Scroll, View, type ScrollRef, type ViewRef } from "nsh";
import { presentation } from "./Presentation";
import { destinationRows, openDestination } from "./Destinations";
import type { CatalogSources } from "./GuideServices";
import type { GuideHeaderFrame, RailFrame, RailRow } from "./native";

const { RailPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function railFrame(surface: number) {
  return RailPilot.frame(surface);
}

// A new frame draws the rows again: keep where each window's list was.
const offsets = new Map<number, number>();

/** The items of Patina's panel, for every page that shows it. */
export function railItems(
  frame: RailFrame,
  press: (action: number) => void,
  middle: JSX.Element | null = null,
) {
  const {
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
      onPress: () => press(action),
    });
  const top = frame.rows.filter((item) => !item.bottom);
  const bottom = <View>{frame.rows.filter((item) => item.bottom).map(row)}</View>;
  if (!frame.scrolls) {
    return [<View>{top.map(row)}</View>, middle, <View style={{ flex: 1 }} />, bottom];
  }
  // On a phone the list scrolls and Settings keeps its place under it.
  const focusable = (item: RailRow) => {
    if (item.background === "transparent") return row(item);
    let node: ViewRef | null = null;
    return (
      <View
        ref={(current) => { node = current; }}
        onLayout={() => node?.reveal({ vertical: "nearest", animated: false })}
      >
        {row(item)}
      </View>
    );
  };
  return [
    <Scroll
      ref={(node: ScrollRef | null) => {
        const y = offsets.get(frame.surface) ?? 0;
        if (node && y > 0) node.scrollTo({ y, animated: false });
      }}
      onScroll={(e) => { offsets.set(frame.surface, e.offset.y); }}
      style={{ flex: 1 }}
    >
      {top.map(focusable)}
      {middle}
    </Scroll>,
    bottom,
  ];
}

export function Rail(
  frame: RailFrame,
  open?: (id: string, rail: RailFrame) => void,
) {
  if (!frame.mount) return null;
  const { surface, mount, version } = frame;
  return (
    <View testID="tsx-navigation-rail" style={{ flex: 1 }}>
      {railItems(
        frame,
        (action) => RailPilot.press({ surface, mount, version, action }),
        open && frame.expanded ? destinationRows(frame, open) : null,
      )}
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
