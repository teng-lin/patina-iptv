// Loaded only by the private bundle in check-bundles.sh.
import { nativeModule, signal, Text, View } from "nsh";

import { recordingsChrome } from "../Recordings";
import type { RecordingsCommand, RecordingsFrame } from "../native";

const { RecordingsPilot } = nativeModule<typeof import("../native")>("patina/desktop");

export function recordingsConfirmProbe() {
  const saved = signal<RecordingsCommand | undefined>(undefined);
  const replayed = signal(false);
  const savedReturn = signal<RecordingsCommand | undefined>(undefined);
  const returnReplayed = signal(false);

  return (frame: RecordingsFrame) => {
    const confirmation = frame.confirm;
    if (!confirmation) {
      const nowPlaying = frame.nowPlaying;
      if (!nowPlaying) return recordingsChrome(frame);
      return (
        <View>
          {recordingsChrome(frame)}
          {() => {
            const previous = savedReturn();
            if (previous) {
              const same = previous.surface === frame.surface && previous.mount === frame.mount
                && previous.version === frame.version && previous.action === nowPlaying.action;
              return (
                <View>
                  <Text testID="recordings-return-saved">Saved test return</Text>
                  {same ? <Text testID="recordings-return-stamp-stable">Same return command</Text> : null}
                </View>
              );
            }
            return (
              <View testID="recordings-save-return" accessible role="button"
                accessibilityLabel="Save test return"
                onPress={() => savedReturn.set({
                  surface: frame.surface, mount: frame.mount, version: frame.version,
                  action: nowPlaying.action,
                })}>
                <Text>Save test return</Text>
              </View>
            );
          }}
        </View>
      );
    }

    return (
      <View testID="recordings-confirm-probe">
        {recordingsChrome(frame)}
        {() => {
          const previous = savedReturn();
          if (!previous || previous.surface !== frame.surface) return null;
          return (
            <View>
              <View testID="recordings-replay-return" accessible role="button"
                accessibilityLabel="Replay test return"
                onPress={() => {
                  RecordingsPilot.send(previous);
                  returnReplayed.set(true);
                }}>
                <Text>Replay test return</Text>
              </View>
              {() => returnReplayed()
                ? <Text testID="recordings-return-replayed">Replayed test return</Text>
                : null}
            </View>
          );
        }}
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
