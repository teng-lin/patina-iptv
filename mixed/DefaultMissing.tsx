import { Text, View } from "nsh";

import { PATINA_THEME } from "./DefaultTheme";

interface MissingAction {
  label: string;
  onPress: () => void;
}

export interface DefaultMissingProps {
  summary: string;
  scale: number;
  textScale: number;
  showActions: boolean;
  disabled: boolean;
  review?: MissingAction;
  dismiss?: MissingAction;
}

/** Missing favorites summary with optional review and dismiss controls. */
export function DefaultMissing(panel: DefaultMissingProps) {
  const scale = panel.scale > 0 ? panel.scale : 1;
  const textScale = panel.textScale > 0 ? panel.textScale : scale;
  const muted = panel.disabled;

  return (
    <View
      testID="missing-favorites-banner"
      style={{
        flexDirection: "row",
        alignItems: "center",
        gap: Math.round(12 * scale),
        paddingHorizontal: Math.round(16 * scale),
        paddingVertical: Math.round(6 * scale),
      }}
    >
      <Text
        style={{
          flex: 1,
          fontSize: Math.round(14 * textScale),
          color: PATINA_THEME.secondaryText,
        }}
      >
        {panel.summary}
      </Text>
      {panel.showActions ? (
        <View
          style={{
            flexDirection: "row",
            gap: Math.round(12 * scale),
          }}
        >
          {panel.review ? (
            <View
              testID="missing-favorites-review"
              accessible
              role="button"
              accessibilityLabel={panel.review.label}
              accessibilityState={{ disabled: muted }}
              disabled={muted}
              onPress={panel.review.onPress}
              style={{
                minHeight: Math.round(36 * scale),
                paddingHorizontal: Math.round(14 * scale),
                alignItems: "center",
                justifyContent: "center",
                borderRadius: Math.round(6 * scale),
                backgroundColor: PATINA_THEME.restingBg,
                opacity: muted ? 0.5 : 1,
              }}
            >
              <Text
                style={{
                  fontSize: Math.round(14 * textScale),
                  fontWeight: "500",
                  color: PATINA_THEME.listText,
                }}
              >
                {panel.review.label}
              </Text>
            </View>
          ) : null}
          {panel.dismiss ? (
            <View
              testID="missing-favorites-dismiss"
              accessible
              role="button"
              accessibilityLabel={panel.dismiss.label}
              accessibilityState={{ disabled: muted }}
              disabled={muted}
              onPress={panel.dismiss.onPress}
              style={{
                minHeight: Math.round(36 * scale),
                paddingHorizontal: Math.round(14 * scale),
                alignItems: "center",
                justifyContent: "center",
                borderRadius: Math.round(6 * scale),
                backgroundColor: PATINA_THEME.restingBg,
                opacity: muted ? 0.5 : 1,
              }}
            >
              <Text
                style={{
                  fontSize: Math.round(14 * textScale),
                  fontWeight: "500",
                  color: PATINA_THEME.listText,
                }}
              >
                ×
              </Text>
            </View>
          ) : null}
        </View>
      ) : null}
    </View>
  );
}
