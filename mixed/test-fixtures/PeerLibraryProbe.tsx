// Mounted only by the private test bundle made in check-bundles.sh.
import { nativeModule, signal, Text, View } from "nsh";

import { renderBackup } from "../Backup";
import { renderWizard } from "../Wizard";
import type { BackupCommand, BackupFrame, WizardFrame } from "../native";

const { BackupPilot, WizardPilot } = nativeModule<typeof import("../native")>("patina/desktop");

export function peerLibraryProbes() {
  return {
    backup: replay(renderBackup, "backup-cancel", (command) => BackupPilot.send(command)),
    wizard: replay(renderWizard, "wizard-source-back", (command) => WizardPilot.send(command)),
  };
}

function replay<Frame extends BackupFrame | WizardFrame>(
  render: (frame: Frame) => ReturnType<typeof renderBackup>,
  actionId: string,
  send: (command: BackupCommand) => void,
) {
  const savedBySurface = new Map<number, BackupCommand>();
  const saved = signal(0);
  const replayed = signal(0);
  return (frame: Frame) => (
    <View style={{ flex: 1 }}>
      {render(frame)}
      {() => {
        saved();
        const previous = savedBySurface.get(frame.surface);
        const action = frame.actions.find((item) => item.id === actionId && !item.disabled);
        if (!action) return null;
        if (!previous) {
          return (
            <View testID="save-library-action" accessible role="button"
              accessibilityLabel="Save test action"
              onPress={() => {
                savedBySurface.set(frame.surface, {
                  surface: frame.surface, mount: frame.mount, version: frame.version, action: action.action,
                });
                saved.set(saved() + 1);
              }}>
              <Text>Save test action</Text>
            </View>
          );
        }
        if (previous.mount === frame.mount) {
          return <Text testID="saved-library-action">Saved test action</Text>;
        }
        return (
          <View>
            <View testID="replay-library-action" accessible role="button"
              accessibilityLabel="Replay test action"
              onPress={() => {
                send(previous);
                replayed.set(frame.mount);
              }}>
              <Text>Replay test action</Text>
            </View>
            {() => replayed() === frame.mount
              ? <Text testID="replayed-library-action">Replayed test action</Text>
              : null}
          </View>
        );
      }}
    </View>
  );
}
