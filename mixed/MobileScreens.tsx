// Shared opt-in mobile multi-screen TSX entry (Android tablet and iOS/iPadOS).
// Mounts primary surface 0 only, with no desktop Window, no peer surfaces, and
// no desktop-only guide or channel host slots.
import { mount, nativeModule, View } from "nsh";
import { Backup } from "./Backup";
import { chooserSlot } from "./Chooser";
import { DeviceSync } from "./DeviceSync";
import { favoritesChrome } from "./Favorites";
import { guideHeaderChrome } from "./GuideHeader";
import { CustomGroups, customGroupsFrame } from "./CustomGroups";
import { DescriptionBody, MenuBody } from "./Menu";
import { missingFavoritesChrome } from "./MissingFavorites";
import { Rail, railFrame } from "./Rail";
import { guideInspectChrome } from "./GuideInspect";
import { GuideRepair } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { organizationChrome } from "./Organization";
import { pickerChrome } from "./PickerChrome";
import { PlaylistsHeader, PlaylistsModal } from "./Playlists";
import { Recordings } from "./Recordings";
import { RemoteEditor } from "./RemoteEditor";
import { Sports, sportsFrame } from "./Sports";
import { Wizard } from "./Wizard";
import { searchChromeRenderers } from "./Search";
import type { DescriptionCommand, GuideHeaderCommand, MenuCommand, RemoteEditorCommand, SearchCommand } from "./native";
import { editorFor } from "./TextEditor";
import { SettingsBridge, Settings, Pages } from "./Settings";

const {
  BackupPilot, ChooserPilot, DeviceSyncPilot, FavoritesPilot, GuideHeaderPilot,
  GuideRepairPilot, GuideSourcesPilot, MenuPilot, OrganizationPilot,
  MixedRoot, PickerChrome, PlaylistsPilot, RecordingsPilot, RemoteEditorPilot, SearchPilot, WizardPilot,
} = nativeModule<typeof import("./native")>("patina/desktop");

export async function mountMobileScreens() {
  const [
    backup, guideRepair, guideSources, playlists, wizard,
    sportsMain, mainRecordings, mainSettings,
    guideAssign, channelPicker, customGroups, remoteEditor,
    rail, menu, playlistMenu, description, guideHeader, favorites, organization, chooser, deviceSync,
  ] = await Promise.all([
    BackupPilot.frame(0),
    GuideRepairPilot.frame(0),
    GuideSourcesPilot.frame(0),
    PlaylistsPilot.frame(0),
    WizardPilot.frame(0),
    sportsFrame(0),
    RecordingsPilot.frame(0),
    SettingsBridge.frame(0),
    PickerChrome.guideFrame(0),
    PickerChrome.channelFrame(0),
    customGroupsFrame(),
    RemoteEditorPilot.frame(),
    railFrame(0),
    MenuPilot.menuFrame(0),
    MenuPilot.playlistMenuFrame(0),
    MenuPilot.descriptionFrame(0),
    GuideHeaderPilot.frame(0),
    FavoritesPilot.frame(0),
    OrganizationPilot.frame(0),
    ChooserPilot.frame(0, false),
    DeviceSyncPilot.frame(0),
  ]);

  const sendMenu = (command: MenuCommand) => MenuPilot.sendMenu(command);
  const sendPlaylistMenu = (command: MenuCommand) => MenuPilot.sendPlaylistMenu(command);
  const recordDescription = (command: DescriptionCommand) => MenuPilot.recordDescription(command);
  const sendGuideHeader = (command: GuideHeaderCommand) => GuideHeaderPilot.send(command);
  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  const sendRemote = (command: RemoteEditorCommand) => RemoteEditorPilot.send(command);
  mount(() => {
    const header = guideHeaderChrome(guideHeader, sendGuideHeader);
    const favoriteEditor = favoritesChrome(favorites);
    const libraryEditor = organizationChrome(organization, OrganizationPilot);
    const search = searchChromeRenderers(sendSearch);
    const guide = pickerChrome(guideAssign, true);
    const channel = pickerChrome(channelPicker, false);
    return (
      <MixedRoot
        rail={<View style={{ flex: 1 }}>{() => Rail(rail())}</View>}
        menu={<View testID="tsx-menu" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(menu(), sendMenu)}</View>}
        playlistMenu={<View testID="tsx-playlist-menu" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(playlistMenu(), sendPlaylistMenu)}</View>}
        description={<View testID="tsx-description" style={{ width: "100%" }}>{() => DescriptionBody(description(), recordDescription)}</View>}
        guideHeaderDetails={header.details}
        guideRulerLabel={header.ruler}
        guideEmptyState={header.empty}
        favoritesHeader={favoriteEditor.header}
        favoritesMenu={favoriteEditor.menu}
        organizationHeader={libraryEditor.header}
        organizationControls={libraryEditor.controls}
        organizationModal={libraryEditor.modal}
        chooserItems={chooserSlot(chooser, false)}
        deviceSync={<View testID="tsx-device-sync" style={{ flex: 1 }}>{() => DeviceSync(deviceSync())}</View>}
        backup={
          <View testID="tsx-backup" style={{ flex: 1 }}>
            {() => Backup(backup())}
          </View>
        }
        renderGuideInspect={guideInspectChrome}
        renderMissingFavoritesBanner={missingFavoritesChrome}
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
        guideAssignTitle={guide.title}
        guideAssignActions={guide.actions}
        channelPickerTitle={channel.title}
        channelPickerActions={channel.actions}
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
