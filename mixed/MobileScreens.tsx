// Shared opt-in mobile multi-screen TSX entry (Android tablet and iOS/iPadOS).
// Mounts primary surface 0 only, with no desktop Window, no peer surfaces, and
// no desktop-only guide or channel host slots.
import { mount, nativeModule, View } from "nsh";
import { Backup } from "./Backup";
import { GuideInspect } from "./GuideInspect";
import { GuideRepair } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { Playlists } from "./Playlists";
import { Recordings } from "./Recordings";
import { Sports, sportsFrame } from "./Sports";
import { Wizard } from "./Wizard";
import { searchChrome } from "./Search";
import type { SearchCommand } from "./native";
import { editorFor } from "./TextEditor";
import { SettingsBridge, Settings, Pages } from "./Settings";

const {
  BackupPilot, GuideInspectPilot, GuideRepairPilot, GuideSourcesPilot,
  MixedRoot, PlaylistsPilot, RecordingsPilot, SearchPilot, WizardPilot,
} = nativeModule<typeof import("./native")>("patina/desktop");

export async function mountMobileScreens() {
  const [
    backup, guideInspect, guideRepair, guideSources, playlists, wizard,
    searchMain, sportsMain, mainRecordings, mainSettings,
  ] = await Promise.all([
    BackupPilot.frame(0),
    GuideInspectPilot.frame(0),
    GuideRepairPilot.frame(0),
    GuideSourcesPilot.frame(0),
    PlaylistsPilot.frame(0),
    WizardPilot.frame(0),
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
        backup={
          <View testID="tsx-backup" style={{ flex: 1 }}>
            {() => Backup(backup())}
          </View>
        }
        guideInspect={
          <View testID="tsx-guide-inspect">{() => GuideInspect(guideInspect())}</View>
        }
        guideRepair={
          <View testID="tsx-guide-repair" style={{ width: "100%" }}>
            {() => GuideRepair(guideRepair())}
          </View>
        }
        guideSources={
          <View testID="tsx-guide-sources">{() => GuideSourcesHeader(guideSources())}</View>
        }
        guideSourcesModal={
          <View testID="tsx-guide-sources-modal" style={{ flex: 1, pointerEvents: "box-none" }}>
            {() => GuideSourcesModal(guideSources())}
          </View>
        }
        playlists={
          <View testID="tsx-playlists" style={{ flex: 1, width: "100%" }}>
            {() => Playlists(playlists())}
          </View>
        }
        wizard={
          <View testID="tsx-wizard" style={{ flex: 1 }}>
            {() => Wizard(wizard())}
          </View>
        }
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
