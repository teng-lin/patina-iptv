import { detailView } from "./FullViews";
import { nativeModule, View } from "nsh";

import type { VodFrame } from "./native";
import { presentation } from "./Presentation";

const { VodPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function VodDetailInfo(panel: VodFrame) {
  if (!panel.visible) return null;

  const send = (action: number) =>
    VodPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      action,
    });

  return presentation().DefaultMediaDetail({
    visible: panel.visible,
    title: panel.title,
    metadata: panel.metadata,
    plot: panel.plot,
    titleSize: panel.titleSize,
    bodySize: panel.bodySize,
    gap: panel.gap,
    titlePaddingRight: panel.titlePaddingRight,
    buttonHeight: panel.buttonHeight,
    buttonPaddingX: panel.buttonPaddingX,
    buttonRadius: panel.buttonRadius,
    buttonTextSize: panel.buttonTextSize,
    seasonOnly: panel.seasonOnly,
    actions: panel.actions.map(({ id, title, selected, highlighted, action }) => ({
      id,
      title,
      selected,
      highlighted,
      onPress: action ? () => send(action) : undefined,
    })),
  });
}

export function renderVodDetail(panel: VodFrame) {
  if (panel.fullScreen)
    return detailView(panel, (action) =>
      VodPilot.send({
        surface: panel.surface,
        mount: panel.mount,
        action,
      }),
    );
  return panel.seasonOnly ? (
    VodDetailInfo(panel)
  ) : (
    <View testID="tsx-vod-detail">{VodDetailInfo(panel)}</View>
  );
}
