import { nativeModule, Scroll, Text, View } from "nsh";
import type { CustomGroupsFrame } from "./native";
import { revealAfterLayout } from "./SettingsPageView";

const { CustomGroupsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function CustomGroups(frame: CustomGroupsFrame) {
  if (!frame.title) return null;
  const disabled = frame.mount === 0;
  const press = (action: number) => disabled ? undefined : () =>
    CustomGroupsPilot.send({ surface: frame.surface, mount: frame.mount, version: frame.version, action });
  const font = { fontFamily: frame.font, color: frame.text };
  const secondary = { fontFamily: frame.font, color: frame.secondary };
  return (
    <View testID="tsx-custom-groups" style={{ gap: frame.gap }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: frame.gap }}>
        <Text style={{ ...font, fontSize: frame.titleSize, flex: 1, numberOfLines: 1 }}>{frame.title}</Text>
        {frame.close ? (
          <View testID="custom-groups-close" accessible role="button" accessibilityLabel={frame.close}
            accessibilityState={{ disabled }} onPress={press(0)} style={{
              minHeight: frame.closeHeight, paddingHorizontal: frame.closePadding, maxWidth: "100%",
              alignItems: "center", justifyContent: "center", borderRadius: frame.radius,
              backgroundColor: frame.closeBackground,
            }}>
            <Text style={{ ...font, fontSize: frame.buttonSize, fontWeight: "500" }}>{frame.close}</Text>
          </View>
        ) : null}
      </View>
      <Text style={{ ...secondary, fontSize: frame.captionSize }}>{frame.caption}</Text>
      <Text style={{ ...secondary, fontSize: frame.bodySize }}>{frame.status}</Text>
      <Text style={{ ...secondary, fontSize: frame.summarySize }}>{frame.summary}</Text>
      <Scroll style={{ height: frame.actionsHeight }}>
        {frame.actions.map((row) => {
          const reveal = revealAfterLayout(row.focused && !disabled ? "nearest" : undefined);
          return (
            <View testID={row.id} ref={reveal.ref} onLayout={reveal.onLayout}
              accessible role="button" accessibilityLabel={row.label}
              accessibilityState={{ selected: row.focused, disabled }} onPress={press(row.action)}
              style={{
                height: frame.rowHeight, marginVertical: frame.rowMargin, paddingHorizontal: frame.rowPadding,
                borderRadius: frame.radius, justifyContent: "center", backgroundColor: row.background,
              }}>
              <Text style={{ ...font, color: row.color, fontSize: frame.itemSize, numberOfLines: 1 }}>{row.label}</Text>
            </View>
          );
        })}
      </Scroll>
    </View>
  );
}

// Rust supplies one frame from the window that places this editor chrome.
export function customGroupsChrome(frame: CustomGroupsFrame) {
  return <View>{CustomGroups(frame)}</View>;
}
