import { nativeModule, View } from "nsh";

import type { MissingFavoritesBannerFrame } from "./native";
import { presentation } from "./Presentation";

const { MissingFavoritesPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function MissingFavoritesBanner(panel: MissingFavoritesBannerFrame) {
  if (!panel.visible) return null;

  const { surface, mount, version, showActions } = panel;
  const offer = (label: string, action: number) => {
    if (!showActions || !label || !(action > 0)) return undefined;
    return {
      label,
      onPress: () => {
        if (mount === 0) return;
        MissingFavoritesPilot.send({ surface, mount, version, action });
      },
    };
  };

  return presentation().DefaultMissing({
    summary: panel.summary,
    scale: panel.scale,
    textScale: panel.textScale,
    showActions,
    disabled: mount === 0,
    review: offer(panel.reviewLabel, panel.reviewAction),
    dismiss: offer(panel.dismissLabel, panel.dismissAction),
  });
}

// Rust supplies one frame from the window that places this banner.
export function missingFavoritesChrome(panel: MissingFavoritesBannerFrame) {
  return (
    <View testID="tsx-missing-favorites-banner">
      {MissingFavoritesBanner(panel)}
    </View>
  );
}
