import { nativeModule, Text, View } from "nsh";

import type { MissingFavoritesBannerFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { MissingFavoritesPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function MissingFavoritesBanner(panel: MissingFavoritesBannerFrame) {
  if (!panel.visible) return null;

  const scale = panel.scale > 0 ? panel.scale : 1;
  const textScale = panel.textScale > 0 ? panel.textScale : scale;
  const muted = panel.mount === 0;
  const send = (action: number) => {
    if (muted || !action) return;
    MissingFavoritesPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
    });
  };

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
          {panel.reviewAction > 0 && panel.reviewLabel ? (
            <View
              testID="missing-favorites-review"
              accessible
              role="button"
              accessibilityLabel={panel.reviewLabel}
              accessibilityState={{ disabled: muted }}
              disabled={muted}
              onPress={() => send(panel.reviewAction)}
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
                {panel.reviewLabel}
              </Text>
            </View>
          ) : null}
          {panel.dismissAction > 0 && panel.dismissLabel ? (
            <View
              testID="missing-favorites-dismiss"
              accessible
              role="button"
              accessibilityLabel={panel.dismissLabel}
              accessibilityState={{ disabled: muted }}
              disabled={muted}
              onPress={() => send(panel.dismissAction)}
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

// Rust supplies one frame from the window that places this banner.
export function missingFavoritesChrome(panel: MissingFavoritesBannerFrame) {
  return (
    <View testID="tsx-missing-favorites-banner">
      {MissingFavoritesBanner(panel)}
    </View>
  );
}
