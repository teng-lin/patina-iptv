import { nativeModule, View } from "nsh";

import type { BackupFrame } from "./native";
import { LibraryPanel } from "./LibraryPanel";

const { BackupPilot } = nativeModule<typeof import("./native")>("patina/desktop");

function Backup(panel: BackupFrame) {
  if (!panel.open) return null;

  return (
    <LibraryPanel
      testID="restore-review"
      scrollKey={`backup:${panel.surface}`}
      scrollMount={panel.mount}
      scrollSeq={panel.scrollSeq}
      scrollDir={panel.scrollDir}
      revealFocus={panel.reveal}
      kicker={panel.kicker}
      title={panel.title}
      subtitle={panel.subtitle}
      warning={panel.warning}
      warningTestID="restore-warning"
      rows={panel.rows}
      actions={panel.actions}
      panelBg={panel.panelBg}
      altBg={panel.altBg}
      accentLight={panel.accentLight}
      textFactor={panel.textFactor}
      onAction={(action) =>
        BackupPilot.send({
          surface: panel.surface,
          mount: panel.mount,
          version: panel.version,
          action,
        })
      }
    />
  );
}

export function renderBackup(panel: BackupFrame) {
  return <View testID="tsx-backup" style={{ flex: 1 }}>{Backup(panel)}</View>;
}
