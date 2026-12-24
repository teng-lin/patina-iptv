import { nativeModule, View } from "nsh";
import { presentation } from "./Presentation";
import type { CustomGroupsFrame } from "./native";
import { revealAfterLayout } from "./SettingsPageView";

const { CustomGroupsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function CustomGroups(frame: CustomGroupsFrame) {
  if (!frame.title) return null;
  const { surface, mount, version } = frame;
  const disabled = mount === 0;
  const press = (action: number) => disabled ? undefined : () =>
    CustomGroupsPilot.send({ surface, mount, version, action });

  return presentation().DefaultCustomGroups({
    title: frame.title,
    caption: frame.caption,
    status: frame.status,
    summary: frame.summary,
    close: frame.close,
    font: frame.font,
    titleSize: frame.titleSize,
    captionSize: frame.captionSize,
    bodySize: frame.bodySize,
    summarySize: frame.summarySize,
    itemSize: frame.itemSize,
    buttonSize: frame.buttonSize,
    gap: frame.gap,
    rowHeight: frame.rowHeight,
    rowMargin: frame.rowMargin,
    rowPadding: frame.rowPadding,
    actionsHeight: frame.actionsHeight,
    closeHeight: frame.closeHeight,
    closePadding: frame.closePadding,
    closeBackground: frame.closeBackground,
    radius: frame.radius,
    text: frame.text,
    secondary: frame.secondary,
    disabled,
    onClose: frame.close ? press(0) : undefined,
    actions: frame.actions.map(row => ({
      id: row.id,
      label: row.label,
      focused: row.focused,
      background: row.background,
      color: row.color,
      onPress: press(row.action),
      ...revealAfterLayout(row.focused && !disabled ? "nearest" : undefined),
    })),
  });
}

// Rust supplies one frame from the window that places this editor chrome.
export function customGroupsChrome(frame: CustomGroupsFrame) {
  return <View>{CustomGroups(frame)}</View>;
}
