import { nativeModule, View } from "nsh";

import type { WizardFrame } from "./native";
import { LibraryPanel } from "./LibraryPanel";

const { WizardPilot } = nativeModule<typeof import("./native")>("patina/desktop");

function Wizard(panel: WizardFrame) {
  if (!panel.open) return null;

  return (
    <LibraryPanel
      testID={panel.screenId}
      scrollKey={`wizard:${panel.surface}:${panel.screenId}`}
      scrollMount={panel.mount}
      kicker={panel.kicker}
      title={panel.title}
      subtitle={panel.subtitle}
      rows={panel.rows}
      actions={panel.actions}
      panelBg={panel.panelBg}
      altBg={panel.altBg}
      accentLight={panel.accentLight}
      textFactor={panel.textFactor}
      onAction={(action) =>
        WizardPilot.send({
          surface: panel.surface,
          mount: panel.mount,
          version: panel.version,
          action,
        })
      }
    />
  );
}

export function renderWizard(panel: WizardFrame) {
  return <View testID="tsx-wizard" style={{ flex: 1 }}>{Wizard(panel)}</View>;
}
