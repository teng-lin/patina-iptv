// Loaded only by the private bundle in check-bundles.sh.
import { nativeModule, signal, Text, View } from "nsh";

import { recordingsChrome } from "../Recordings";
import type { RecordingsCommand, RecordingsFrame } from "../native";

const { RecordingsPilot } = nativeModule<typeof import("../native")>("patina/desktop");

export function recordingsConfirmProbe() {
  const saved = signal<RecordingsCommand | undefined>(undefined);
  const replayed = signal(false);

  return (frame: RecordingsFrame) => {
    const confirmation = frame.confirm;
    if (!confirmation) return recordingsChrome(frame);

    return (
      <View testID="recordings-confirm-probe">
        {recordingsChrome(frame)}
        {() => {
          const previous = saved();
          if (!previous) {
            return (
              <View testID="recordings-save-confirm" accessible role="button"
                accessibilityLabel="Save test confirmation"
                onPress={() => saved.set({
                  surface: frame.surface, mount: frame.mount, version: frame.version,
                  action: confirmation.confirmAction,
                })}>
                <Text>Save test confirmation</Text>
              </View>
            );
          }
          if (previous.surface !== frame.surface) return null;
          if (previous.mount === frame.mount && previous.version === frame.version) {
            return <Text testID="recordings-confirm-saved">Saved test confirmation</Text>;
          }

          return (
            <View>
              <View testID="recordings-replay-confirm" accessible role="button"
                accessibilityLabel="Replay test confirmation"
                onPress={() => {
                  RecordingsPilot.send(previous);
                  replayed.set(true);
                }}>
                <Text>Replay test confirmation</Text>
              </View>
              {() => replayed()
                ? <Text testID="recordings-confirm-replayed">Replayed test confirmation</Text>
                : null}
            </View>
          );
        }}
      </View>
    );
  };
}
