import { nativeModule, Text, View } from "nsh";

import type { VodActionItem, VodFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { VodPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export async function vodFrame(surface: number) {
  return VodPilot.frame(surface);
}

export function VodDetailInfo(panel: VodFrame) {
  if (!panel.visible) return null;

  const send = (action: number) =>
    VodPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      action,
    });

  const actionButton = (item: VodActionItem) => (
    <View
      testID={item.id}
      accessible
      role="button"
      accessibilityLabel={item.title}
      accessibilityState={{ selected: item.selected, disabled: item.action === 0 }}
      disabled={item.action === 0}
      onPress={() => { if (item.action) send(item.action); }}
      style={{
        minHeight: panel.buttonHeight,
        paddingHorizontal: panel.buttonPaddingX,
        borderRadius: panel.buttonRadius,
        alignItems: "center",
        justifyContent: "center",
        backgroundColor: item.highlighted
          ? PATINA_THEME.focusedCell
          : PATINA_THEME.restingBg,
      }}
    >
      <Text
        style={{
          fontSize: panel.buttonTextSize,
          fontWeight: "500",
          color: item.highlighted
            ? PATINA_THEME.focusedText
            : PATINA_THEME.listText,
        }}
      >
        {item.title}
      </Text>
    </View>
  );

  return (
    <View
      testID="vod-pilot-detail-header"
      style={{
        gap: panel.gap,
      }}
    >
      <Text
        testID="vod-pilot-title"
        accessible
        role="header"
        style={{
          fontSize: panel.titleSize,
          fontWeight: "500",
          numberOfLines: 1,
          paddingRight: panel.titlePaddingRight,
          color: PATINA_THEME.listText,
        }}
      >
        {panel.title}
      </Text>
      {panel.metadata ? (
        <Text
          testID="vod-pilot-metadata"
          style={{
            fontSize: panel.bodySize,
            color: PATINA_THEME.secondaryText,
          }}
        >
          {panel.metadata}
        </Text>
      ) : null}
      {panel.plot ? (
        <Text
          testID="vod-pilot-plot"
          style={{
            fontSize: panel.bodySize,
            numberOfLines: 4,
            color: PATINA_THEME.secondaryText,
          }}
        >
          {panel.plot}
        </Text>
      ) : null}
      {panel.actions.length > 0 ? (
        <View
          testID="vod-pilot-actions"
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            gap: panel.gap,
            paddingTop: panel.gap,
          }}
        >
          {panel.actions.map(actionButton)}
        </View>
      ) : null}
    </View>
  );
}
