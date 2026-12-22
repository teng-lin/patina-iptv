import { signal, Text, View } from "nsh";
import type { PlaylistsFrame } from "../native";
import { playlistsHeaderChrome, playlistsModalChrome } from "../Playlists";

export function playlistsGateProbe() {
  const headerPresent = signal(true);
  const modalPresent = signal(true);
  const modal = (frame: PlaylistsFrame) => (
    <View style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, pointerEvents: "box-none" }}>
      {playlistsModalChrome(frame)}
      <View style={{ position: "absolute", top: 16, left: 16, flexDirection: "row", gap: 8 }}>
        <View testID="drop-header" onPress={() => headerPresent.set(false)}>
          <Text>Drop header</Text>
        </View>
        <View testID="drop-modal" onPress={() => modalPresent.set(false)}>
          <Text>Drop modal</Text>
        </View>
      </View>
    </View>
  );
  return {
    header: () => headerPresent() ? playlistsHeaderChrome : undefined,
    modal: () => modalPresent() ? modal : undefined,
  };
}
