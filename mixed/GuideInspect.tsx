import { nativeModule, View } from "nsh";

import type { GuideInspectFrame } from "./native";
import { presentation } from "./Presentation";

const { GuideInspectPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function GuideInspect(panel: GuideInspectFrame) {
  if (!panel.open) return null;

  const { surface, mount, version } = panel;
  const button = (action: number, label: string) =>
    action > 0 && label
      ? {
          label,
          onPress: () => GuideInspectPilot.send({ surface, mount, version, action }),
        }
      : undefined;

  return presentation().DefaultInspect({
    title: panel.title,
    windowLabel: panel.windowLabel,
    disclaimer: panel.disclaimer,
    busyLabel: panel.busy ? panel.busyLabel : "",
    error: panel.error,
    currentSummary: panel.currentSummary,
    emptySamples: panel.emptySamples,
    back: button(panel.back, panel.backLabel),
    close: button(panel.close, panel.closeLabel),
  });
}

// Rust supplies one frame from the window that places this header.
export function guideInspectChrome(panel: GuideInspectFrame) {
  return <View testID="tsx-guide-inspect">{GuideInspect(panel)}</View>;
}
