// Only imported by the private mounted VOD command replay bundle.
import { nativeModule, signal, Text, View } from "nsh";
import { renderVodDetail } from "../Vod";
import type { VodCommand, VodFrame } from "../native";

const { VodPilot } = nativeModule<typeof import("../native")>("patina/desktop");

export function vodDetailProbe() {
  const saved = signal<VodCommand | null>(null);
  const replays = signal(0);
  const saves = signal(0);
  return (frame: VodFrame) => {
    if (frame.seasonOnly) return renderVodDetail(frame);
    const block = frame.actions.find((item) => item.id === "vod-action-block" && item.action);
    return (
      <View>
        {renderVodDetail(frame)}
        {block ? (
          <View testID="save-vod-action" accessible role="button" accessibilityLabel="Save VOD action"
            onPress={() => {
              saved.set({ surface: frame.surface, mount: frame.mount, action: block.action });
              saves.set(saves() + 1);
            }}>
            <Text>Save VOD action</Text>
          </View>
        ) : null}
        {() => saved() ? (
          <View>
            <Text testID="saved-vod-action">{() => `Saved VOD action ${saves()}`}</Text>
            <View testID="replay-vod-action" accessible role="button" accessibilityLabel="Replay VOD action"
              onPress={async () => {
                const command = saved();
                if (!command) return;
                await VodPilot.send(command);
                replays.set(replays() + 1);
              }}>
              <Text>Replay VOD action</Text>
            </View>
            <Text testID="vod-replay-complete">{() => `VOD replay complete ${replays()}`}</Text>
          </View>
        ) : null}
      </View>
    );
  };
}
