// Shared opt-in mobile multi-screen TSX entry (Android tablet and iOS/iPadOS).
// Mounts primary surface 0 only, with no desktop Window, no peer surfaces, and
// no desktop-only guide or channel host slots.
import { mount, nativeModule, View } from "nsh";
import { Backup } from "./Backup";
import { CustomGroups, customGroupsFrame } from "./CustomGroups";
import { menuChromeRenderers } from "./Menu";
import { Rail, railFrame } from "./Rail";
import { guideInspectChrome } from "./GuideInspect";
import { GuideRepair } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { pickerChromeRenderers } from "./PickerChrome";
import { PlaylistsHeader, PlaylistsModal } from "./Playlists";
import { recordingsChrome } from "./Recordings";
import { RemoteEditor } from "./RemoteEditor";
import { Sports, sportsFrame } from "./Sports";
import { Wizard } from "./Wizard";
import { searchChromeRenderers } from "./Search";
import type { RemoteEditorCommand, SearchCommand } from "./native";
import { editorFor } from "./TextEditor";
import { SettingsBridge, Settings, Pages } from "./Settings";

const {
  BackupPilot, GuideRepairPilot, GuideSourcesPilot,
  MixedRoot, PlaylistsPilot, RemoteEditorPilot, SearchPilot, WizardPilot,
} = nativeModule<typeof import("./native")>("patina/desktop");

export async function mountMobileScreens() {
  const [
    backup, guideRepair, guideSources, playlists, wizard,
    sportsMain, mainSettings,
    customGroups, remoteEditor,
    rail,
  ] = await Promise.all([
    BackupPilot.frame(0),
    GuideRepairPilot.frame(0),
    GuideSourcesPilot.frame(0),
    PlaylistsPilot.frame(0),
    WizardPilot.frame(0),
    sportsFrame(0),
    SettingsBridge.frame(0),
    customGroupsFrame(),
    RemoteEditorPilot.frame(),
    railFrame(0),
  ]);

  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  const sendRemote = (command: RemoteEditorCommand) => RemoteEditorPilot.send(command);
  mount(() => {
    const search = searchChromeRenderers(sendSearch);
    const menu = menuChromeRenderers();
    const guide = pickerChromeRenderers(true);
    const channel = pickerChromeRenderers(false);
    return (
      <MixedRoot
        rail={<View style={{ flex: 1 }}>{() => Rail(rail())}</View>}
        renderMenu={menu.menu}
        renderPlaylistMenu={menu.playlistMenu}
        backup={
          <View testID="tsx-backup" style={{ flex: 1 }}>
            {() => Backup(backup())}
          </View>
        }
        renderGuideInspect={guideInspectChrome}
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
          <View testID="tsx-playlists" style={{ width: "100%" }}>
            {() => PlaylistsHeader(playlists())}
          </View>
        }
        playlistsModal={
          <View testID="tsx-playlists-modal" style={{ flex: 1, pointerEvents: "box-none" }}>
            {() => PlaylistsModal(playlists())}
          </View>
        }
        wizard={
          <View testID="tsx-wizard" style={{ flex: 1 }}>
            {() => Wizard(wizard())}
          </View>
        }
        renderGuideAssignTitle={guide.title}
        renderGuideAssignActions={guide.actions}
        renderChannelPickerTitle={channel.title}
        renderChannelPickerActions={channel.actions}
        customGroups={<View>{() => CustomGroups(customGroups())}</View>}
        remoteEditor={<View style={{ flex: 1 }}>{() => RemoteEditor(remoteEditor(), sendRemote)}</View>}
        renderSearchTitle={search.title}
        renderSearchControls={search.controls}
        renderSearchHint={search.hint}
        renderSearchHistory={search.history}
        renderSearchResults={search.results}
        sports={
          <View testID="tsx-sports" style={{ flex: 1 }}>
            {() => Sports(sportsMain())}
          </View>
        }
        renderRecordings={recordingsChrome}
        renderSettings={({ surface }) =>
          surface === 0 ? (
            <View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>
              {editorFor(mainSettings, SettingsBridge, Settings, Pages)}
            </View>
          ) : null
        }
      />
    );
  });
}
