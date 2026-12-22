import { nativeModule } from "nsh";

import type { DeviceSyncFrame } from "./native";
import { LibraryPanel } from "./LibraryPanel";

const { DeviceSyncPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function DeviceSync(panel: DeviceSyncFrame) {
  if (!panel.open) return null;

  return (
    <LibraryPanel
      testID="device-sync-pilot"
      kicker={panel.kicker}
      title={panel.title}
      subtitle={panel.subtitle}
      warning={panel.warning}
      warningTestID={panel.warningTestId || undefined}
      rows={panel.rows}
      actions={panel.actions}
      panelBg={panel.panelBg}
      altBg={panel.altBg}
      accentLight={panel.accentLight}
      textFactor={panel.textFactor}
      onAction={(action) => {
        if (!action || panel.covered) return;
        DeviceSyncPilot.send({
          surface: panel.surface,
          mount: panel.mount,
          version: panel.version,
          action,
        });
      }}
    />
  );
}
