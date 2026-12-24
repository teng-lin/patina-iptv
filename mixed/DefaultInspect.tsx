import { Text, View } from "nsh";

import { PATINA_THEME } from "./DefaultTheme";

export type DefaultInspectButton = Readonly<{
  label: string;
  onPress: () => void;
}>;

export type DefaultInspectProps = Readonly<{
  title: string;
  windowLabel: string;
  disclaimer: string;
  busyLabel: string;
  error: string;
  currentSummary: string;
  emptySamples: string;
  back?: DefaultInspectButton;
  close?: DefaultInspectButton;
}>;

export function DefaultInspect(panel: DefaultInspectProps) {
  const actionButton = (id: string, { label, onPress }: DefaultInspectButton) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={label}
      onPress={onPress}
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
        {panel.back
          ? actionButton("guide-inspect-back", panel.back)
          : null}
        {panel.close
          ? actionButton("guide-inspect-close", panel.close)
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

      {panel.busyLabel ? (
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
