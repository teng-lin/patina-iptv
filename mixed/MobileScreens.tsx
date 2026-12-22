// Shared opt-in mobile multi-screen TSX entry (Android tablet and iOS/iPadOS).
// Mounts primary surface 0 only, with no desktop Window, no peer surfaces, and
// no desktop-only guide or channel host slots.
import { mount, nativeModule, View } from "nsh";
import { Recordings } from "./Recordings";
import { Sports, sportsFrame } from "./Sports";
import { searchChrome } from "./Search";
import type { SearchCommand } from "./native";
import { editorFor } from "./TextEditor";
import { SettingsBridge, Settings, Pages } from "./Settings";

const { MixedRoot, RecordingsPilot, SearchPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export async function mountMobileScreens() {
  const [searchMain, sportsMain, mainRecordings, mainSettings] = await Promise.all([
    SearchPilot.frame(0),
    sportsFrame(0),
    RecordingsPilot.frame(0),
    SettingsBridge.frame(0),
  ]);

  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  mount(() => {
    const search = searchChrome(searchMain, sendSearch);
    return (
      <MixedRoot
        searchTitle={search.title}
        searchControls={search.controls}
        searchHint={search.hint}
        searchHistory={search.history}
        searchResults={search.results}
        sports={
          <View testID="tsx-sports" style={{ flex: 1 }}>
            {() => Sports(sportsMain())}
          </View>
        }
        recordings={
          <View testID="tsx-recordings">
            {() => Recordings(mainRecordings())}
          </View>
        }
        settings={
          <View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>
            {editorFor(mainSettings, SettingsBridge, Settings, Pages)}
          </View>
        }
      />
    );
  });
}
