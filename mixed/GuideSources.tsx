import { nativeModule, Text, type TextStyle } from "nsh";
import type { GuideSourcesFrame } from "./native";
import { presentation } from "./Presentation";

const { GuideSourcesPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

function commands({ surface, mount, version }: GuideSourcesFrame) {
  return (action: number) => () => GuideSourcesPilot.send({ surface, mount, version, action });
}

// Playlist names and source details stay in host-rendered text slots.
function hostText(id: string, value: string) {
  return (style: TextStyle) => <Text testID={id} style={style}>{value}</Text>;
}

export function GuideSourcesHeader(panel: GuideSourcesFrame) {
  if (!panel.open) return null;

  return presentation().DefaultGuideSourcesHeader({
    renderTitle: hostText("guide-sources-title", panel.title),
    hint: panel.hint,
    notice: panel.notice,
    closeLabel: panel.closeLabel,
    onClose: panel.close > 0 && panel.closeLabel ? commands(panel)(panel.close) : undefined,
  });
}

export function GuideSourcesModal(panel: GuideSourcesFrame) {
  if (!panel.open || !panel.modalKind) return null;

  const command = commands(panel);
  return presentation().DefaultGuideSourcesModal({
    kind: panel.modalKind === "actions" || panel.modalKind === "confirm" ? panel.modalKind : "clear",
    renderTitle: hostText("guide-sources-modal-title", panel.modalTitle),
    renderSubtitle: panel.modalSubtitle ? hostText("guide-sources-modal-subtitle", panel.modalSubtitle) : undefined,
    renderStatus: panel.modalStatus ? hostText("guide-sources-modal-status", panel.modalStatus) : undefined,
    renderBody: panel.modalBody ? hostText("guide-sources-modal-body", panel.modalBody) : undefined,
    onDismiss: command(panel.dismiss),
    actions: panel.actions.map(item => ({
      id: item.id,
      title: item.title,
      focused: item.focused,
      destructive: item.destructive,
      onPress: command(item.action),
      onStepDown: item.stepDown > 0 ? command(item.stepDown) : undefined,
      onStepUp: item.stepUp > 0 ? command(item.stepUp) : undefined,
    })),
  });
}
