import { nativeModule, Text, View } from "nsh";

import type { GuideInspectFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { GuideInspectPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function GuideInspect(panel: GuideInspectFrame) {
  if (!panel.open) return null;

  const send = (action: number) =>
    GuideInspectPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
    });

  const actionButton = (id: string, label: string, action: number) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      onPress={() => send(action)}
      style={{
        minHeight: 48,
        paddingHorizontal: 18,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 6,
        backgroundColor: PATINA_THEME.restingBg,
      }}
    >
      <Text
        style={{
          fontSize: 16,
          fontWeight: "500",
          color: PATINA_THEME.listText,
        }}
      >
        {label}
      </Text>
    </View>
  );

  return (
    <View
      testID="guide-inspect-pilot-header"
      style={{
        gap: 10,
      }}
    >
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: 12,
        }}
      >
        <Text
          testID="guide-inspect-title"
          style={{
            flex: 1,
            fontSize: 24,
            fontWeight: "600",
            color: PATINA_THEME.brightText,
          }}
        >
          {panel.title}
        </Text>
        {panel.back > 0 && panel.backLabel
          ? actionButton("guide-inspect-back", panel.backLabel, panel.back)
          : null}
        {panel.close > 0 && panel.closeLabel
          ? actionButton("guide-inspect-close", panel.closeLabel, panel.close)
          : null}
      </View>

      {panel.windowLabel ? (
        <Text
          testID="guide-inspect-window"
          style={{ fontSize: 15, color: PATINA_THEME.secondaryText }}
        >
          {panel.windowLabel}
        </Text>
      ) : null}

      {panel.disclaimer ? (
        <Text
          testID="guide-inspect-disclaimer"
          style={{ fontSize: 16, color: PATINA_THEME.listText }}
        >
          {panel.disclaimer}
        </Text>
      ) : null}

      {panel.busy && panel.busyLabel ? (
        <Text
          testID="guide-inspect-busy"
          style={{ fontSize: 16, color: PATINA_THEME.listText }}
        >
          {panel.busyLabel}
        </Text>
      ) : null}

      {panel.error ? (
        <Text
          testID="guide-inspect-error"
          style={{ fontSize: 16, color: PATINA_THEME.error }}
        >
          {panel.error}
        </Text>
      ) : null}

      {panel.currentSummary ? (
        <Text
          testID="guide-inspect-current"
          style={{ fontSize: 15, color: PATINA_THEME.secondaryText }}
        >
          {panel.currentSummary}
        </Text>
      ) : null}

      {panel.emptySamples ? (
        <Text
          testID="guide-inspect-empty-samples"
          style={{ fontSize: 16, color: PATINA_THEME.listText }}
        >
          {panel.emptySamples}
        </Text>
      ) : null}
    </View>
  );
}

// Rust supplies one frame from the window that places this header.
export function guideInspectChrome(panel: GuideInspectFrame) {
  return <View testID="tsx-guide-inspect">{GuideInspect(panel)}</View>;
}
