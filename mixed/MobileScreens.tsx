// Shared opt-in mobile multi-screen TSX entry (Android and iOS/iPadOS).
// Mounts primary surface 0 only, with no desktop Window, no peer surfaces, and
// no desktop-only guide or channel host slots.
import { mount, nativeModule, View } from "nsh";
import { Confirmation } from "./Confirmation";
import { startupRecoveryChrome } from "./Recovery";
import { renderBackup } from "./Backup";
import { CastPairing } from "./CastPairing";
import { chooserSlot } from "./Chooser";
import { DeviceSync } from "./DeviceSync";
import { favoritesChrome } from "./Favorites";
import { GameCheck, gameCheckFrame } from "./GameCheck";
import { guideHeaderChrome } from "./GuideHeader";
import { MultiviewMenu } from "./Multiview";
import { Toast, pictureMode } from "./Notifications";
import { ParentalChrome } from "./Parental";
import { PlayBar } from "./PlayBar";
import { PlayerPanels } from "./PlayerPanels";
import { playerStatusChrome } from "./PlayerStatus";
import { VodDetailInfo, vodFrame } from "./Vod";
import { CustomGroups, customGroupsFrame } from "./CustomGroups";
import { DescriptionBody, MenuBody } from "./Menu";
import { missingFavoritesChrome } from "./MissingFavorites";
import { Rail, railFrame } from "./Rail";
import { guideInspectChrome } from "./GuideInspect";
import { guideRepairChrome } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { organizationChrome } from "./Organization";
import { pickerChromeRenderers } from "./PickerChrome";
import { playlistsHeaderChrome, playlistsModalChrome } from "./Playlists";
import { recordingsChrome } from "./Recordings";
import { RemoteEditor } from "./RemoteEditor";
import { Sports, sportsFrame } from "./Sports";
import { vodBrowseText } from "./VodBrowse";
import { renderWizard } from "./Wizard";
import { searchChromeRenderers } from "./Search";
import type { DescriptionCommand, MixedRootProps, GuideHeaderCommand, MenuCommand, RemoteEditorCommand, SearchCommand } from "./native";
import { editorFor } from "./TextEditor";
import { SettingsBridge, Settings, Pages } from "./Settings";

const {
  CastPairingPilot, ChooserPilot, DeviceSyncPilot, DialogPilot, FavoritesPilot,
  GuideHeaderPilot, GuideSourcesPilot, MenuPilot,
  MultiviewPilot, NativeCastPinInput, NativeParentalBody, NotificationsPilot,
  OrganizationPilot, ParentalPilot, PlayBarPilot, PlayerPanelsPilot,
  MixedRoot, RemoteEditorPilot, SearchPilot,
} = nativeModule<typeof import("./native")>("patina/desktop");

export async function mountMobileScreens(renderExitConfirmation?: MixedRootProps["renderExitConfirmation"]) {
  const [
    guideSources,
    sportsMain, mainSettings,
    customGroups, remoteEditor,
    rail, menu, playlistMenu, description, guideHeader, favorites, organization, chooser, deviceSync,
    playBar, playerPanel, multiview, gameCheck, toast, warning, trial, castPairing, parental, vod,
    recoveryDialog,
  ] = await Promise.all([
    GuideSourcesPilot.frame(0),
    sportsFrame(0),
    SettingsBridge.frame(0),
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
    PlayBarPilot.frame(0),
    PlayerPanelsPilot.frame(0),
    MultiviewPilot.frame(),
    gameCheckFrame(),
    NotificationsPilot.toast(0),
    NotificationsPilot.warning(),
    NotificationsPilot.trial(),
    CastPairingPilot.frame(),
    ParentalPilot.frame(),
    vodFrame(0),
    DialogPilot.recoveryFrame(),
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
    const activateToast = (frame: ReturnType<typeof toast>) =>
      NotificationsPilot.activateToast(frame.surface, frame.mount, frame.revision);
    const pictureTrial = pictureMode(trial, NotificationsPilot);
    const guide = pickerChromeRenderers(true);
    const channel = pickerChromeRenderers(false);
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
        renderExitConfirmation={renderExitConfirmation}
        renderBackup={renderBackup}
        renderGuideInspect={guideInspectChrome}
        renderGuideRepair={guideRepairChrome}
        renderMissingFavoritesBanner={missingFavoritesChrome}
        guideSources={
          <View testID="tsx-guide-sources">{() => GuideSourcesHeader(guideSources())}</View>
        }
        guideSourcesModal={
          <View testID="tsx-guide-sources-modal" style={{ flex: 1, pointerEvents: "box-none" }}>
            {() => GuideSourcesModal(guideSources())}
          </View>
        }
        renderPlaylists={playlistsHeaderChrome}
        renderPlaylistsModal={playlistsModalChrome}
        renderWizard={renderWizard}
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
        renderVodBrowse={vodBrowseText}
        sports={
          <View testID="tsx-sports" style={{ width: "100%" }}>
            {() => Sports(sportsMain())}
          </View>
        }
        playBar={<View testID="tsx-play-bar-host" style={{ width: "100%" }}>{() => PlayBar(playBar())}</View>}
        playerPanel={<View testID="tsx-player-panel-host">{() => PlayerPanels(playerPanel())}</View>}
        renderPlayerStatus={playerStatusChrome}
        multiviewMenu={<View testID="tsx-multiview-menu">{() => MultiviewMenu(multiview())}</View>}
        gameCheck={<View testID="tsx-game-check" style={{ position: "absolute", left: 0, right: 0, top: 0, bottom: 0, pointerEvents: "box-none" }}>{() => GameCheck(gameCheck())}</View>}
        toast={<View testID="tsx-toast-host" style={{ maxWidth: "100%", pointerEvents: "box-none" }}>{() => Toast(toast(), activateToast)}</View>}
        rateMatchWarning={<View testID="tsx-rate-match-warning" style={{ maxWidth: "100%", pointerEvents: "none" }}>{() => Toast(warning())}</View>}
        pictureModeTrial={<View testID="tsx-rate-match" style={{ width: "100%", alignItems: "center", pointerEvents: "box-none" }}>{pictureTrial}</View>}
        castPairing={
          <View testID="tsx-cast-pairing">
            {() => CastPairing(
              castPairing(), <NativeCastPinInput />,
              (mount, revision) => CastPairingPilot.cancel(mount, revision),
              (mount, revision) => CastPairingPilot.submit(mount, revision),
            )}
          </View>
        }
        parental={
          <View testID="tsx-parental" style={{ flex: 1 }}>
            {() => ParentalChrome(
              parental(), <NativeParentalBody />,
              (mount, revision) => ParentalPilot.cancel(mount, revision),
            )}
          </View>
        }
        vodDetail={<View testID="tsx-vod-detail">{() => VodDetailInfo(vod())}</View>}
        renderRecordings={recordingsChrome}
        primarySettingsOnly={true}
        recoveryDialog={<View>{() => Confirmation(recoveryDialog(), DialogPilot.sendRecovery)}</View>}
        renderStartupRecovery={startupRecoveryChrome}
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
