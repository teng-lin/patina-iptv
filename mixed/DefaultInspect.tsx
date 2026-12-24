import { Image, Text, View } from "nsh";

import { BACK_BUTTON_STYLE, BACK_ICON, BACK_ICON_STYLE, backRowOffset, PATINA_THEME } from "./DefaultTheme";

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
  // One arrow: a step back where there is one, else out of the page.
  const corner = panel.back ?? panel.close;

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
          ...(corner ? backRowOffset() : {}),
        }}
      >
        {corner ? (
          <View
            testID={panel.back ? "guide-inspect-back" : "guide-inspect-close"}
            accessible
            role="button"
            accessibilityLabel={corner.label}
            onPress={corner.onPress}
            style={BACK_BUTTON_STYLE}
          >
            <Image src={BACK_ICON} style={BACK_ICON_STYLE} />
          </View>
        ) : null}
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
