import { nativeModule, View } from "nsh";

import { LibraryPanel } from "./LibraryPanel";
import type { GuideRepairFrame } from "./native";

const { GuideRepairPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function GuideRepair(panel: GuideRepairFrame) {
  if (!panel.open) return null;

  const send = (action: number) => {
    if (!action || panel.covered) return;
    GuideRepairPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
    });
  };

  return (
    <LibraryPanel
      testID="guide-repair-pilot-panel"
      scrollKey={`guide-repair:${panel.surface}`}
      scrollMount={panel.mount}
      kicker={panel.kicker}
      title={panel.title}
      subtitle={panel.subtitle}
      warning={panel.warning}
      warningTestID="guide-repair-incomplete-warning"
      rows={panel.rows}
      actions={panel.actions}
      onAction={send}
    />
  );
}

// Rust supplies one frame from the window that places this repair panel.
export function guideRepairChrome(panel: GuideRepairFrame) {
  return (
    <View testID="tsx-guide-repair" style={{ width: "100%" }}>
      {GuideRepair(panel)}
    </View>
  );
}
