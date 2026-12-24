import { nativeModule } from "nsh";
import type { PlayerPanelFrame } from "./native";
import { presentation } from "./Presentation";

const { PlayerPanelsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function PlayerPanels(panel: PlayerPanelFrame) {
  if (panel.actions.length === 0) return null;
  const { surface, mount, version } = panel;
  return presentation().DefaultPlayerPanels({
    focusBorder: panel.focusBorder,
    focusFill: panel.focusFill,
    actions: panel.actions.map(({ action, label, description, focused, disabled }) => ({
      label, description, focused, disabled,
      onPress: () => PlayerPanelsPilot.send({ surface, mount, version, action }),
    })),
  });
}
