// Shared opt-in mobile multi-screen TSX entry (Android and iOS/iPadOS).
// Mounts primary surface 0 only, with no desktop Window, no peer surfaces, and
// no desktop-only guide or channel host slots.
import { uiUpdatesAvailable } from "./UiUpdates";
import { mount, nativeModule, View } from "nsh";
import { Confirmation } from "./Confirmation";
import { startupRecoveryChrome } from "./Recovery";
import { renderBackup } from "./Backup";
import { CastPairing } from "./CastPairing";
import { chooserSlot } from "./Chooser";
import { customGroupsChrome } from "./CustomGroups";
import { DeviceSync } from "./DeviceSync";
import { favoritesChrome } from "./Favorites";
import { GameCheck, gameCheckFrame } from "./GameCheck";
import { guideHeaderRenderers } from "./GuideHeader";
import { menuChromeRenderers } from "./Menu";
import { missingFavoritesChrome } from "./MissingFavorites";
import { MultiviewControls, MultiviewMenu } from "./Multiview";
import { Toast, pictureMode } from "./Notifications";
import { ParentalChrome } from "./Parental";
import { PlayBar, playBarHeader } from "./PlayBar";
import { PlayerPanels } from "./PlayerPanels";
import { playerInfoChrome } from "./PlayerInfo";
import { playerStatusChrome } from "./PlayerStatus";
import { channelPreviewChrome } from "./ChannelPreview";
import { renderVodDetail } from "./Vod";
import { available as galleryAvailable, followLayoutChoice, layoutInUse, layoutNotice } from "./GuideGallery";
import { popupColors, screenSelection } from "./ScreenSlot";
import { groupBrowserRenderer } from "./GroupBrowser";
import { Rail, railFrame } from "./Rail";
import { guideInspectChrome } from "./GuideInspect";
import { guideRepairChrome } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { organizationChrome } from "./Organization";
import { pickerChromeRenderers } from "./PickerChrome";
import { playlistsHeaderChrome, playlistsModalChrome } from "./Playlists";
import { recordingsChrome } from "./Recordings";
import { remoteEditorChrome } from "./RemoteEditor";
import { sportsChrome } from "./Sports";
import { vodBrowseText } from "./VodBrowse";
import { renderWizard } from "./Wizard";
import { searchChromeRenderers } from "./Search";
import type { GuideHeaderCommand, MixedRootProps, SearchCommand } from "./native";
import { editorFor } from "./TextEditor";
import { SettingsBridge, Settings, Pages } from "./Settings";

const {
  CastPairingPilot, ChooserPilot, DeviceSyncPilot, DialogPilot, FavoritesPilot,
  GroupBrowserPilot, GuideHeaderPilot, GuideSourcesPilot, RailPilot,
  MultiviewPilot, NativeCastPinInput, NativeParentalBody, NotificationsPilot,
  OrganizationPilot, ParentalPilot, PlayBarPilot, PlayerPanelsPilot,
  MixedRoot, SearchPilot,
} = nativeModule<typeof import("./native")>("patina/desktop");

export async function mountMobileScreens({
  renderExitConfirmation,
  renderUpdates,
}: {
  renderExitConfirmation?: MixedRootProps["renderExitConfirmation"];
  renderUpdates?: () => MixedRootProps["updates"];
} = {}) {
  const [
    guideSources,
    mainSettings,
    rail, guideHeader, favorites, organization, groupBrowser, chooser, deviceSync,
    playBar, playerPanel, multiview, gameCheck, toast, warning, trial, castPairing, parental,
    recoveryDialog,
  ] = await Promise.all([
    GuideSourcesPilot.frame(0),
    SettingsBridge.frame(0),
    railFrame(0),
    GuideHeaderPilot.frame(0),
    FavoritesPilot.frame(0),
    OrganizationPilot.frame(0),
    GroupBrowserPilot.frame(0),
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
    DialogPilot.recoveryFrame(),
  ]);

  const sendGuideHeader = (command: GuideHeaderCommand) => GuideHeaderPilot.send(command);
  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  mount(() => {
    followLayoutChoice(mainSettings);
    const selection = screenSelection();
    const header = guideHeaderRenderers(
      [guideHeader], sendGuideHeader, [rail], command => RailPilot.navigate(command),
    );
    const favoriteEditor = favoritesChrome(favorites);
    const libraryEditor = organizationChrome(organization, OrganizationPilot);
    const search = searchChromeRenderers(sendSearch);
    const menu = menuChromeRenderers();
    const groups = groupBrowserRenderer([groupBrowser]);
    const activateToast = (frame: ReturnType<typeof toast>) =>
      NotificationsPilot.activateToast(frame.surface, frame.mount, frame.revision);
    const pictureTrial = pictureMode(trial, NotificationsPilot);
    const guide = pickerChromeRenderers(true);
    const channel = pickerChromeRenderers(false);
    return (
      <MixedRoot
        rail={<View style={{ flex: 1 }}>{() => Rail(rail())}</View>}
        renderMenu={menu.menu}
        renderGroupBrowser={galleryAvailable() ? groups() : undefined}
        popupColors={galleryAvailable() ? popupColors() : undefined}
        renderPlaylistMenu={menu.playlistMenu}
        renderDescription={menu.description}
        customSurfaces={galleryAvailable() ? selection() : undefined}
        renderGuideLineup={galleryAvailable() ? header.lineup : undefined}
        renderGuideHeader={header.header}
        renderGuideRuler={header.ruler}
        renderGuideEmpty={header.empty}
        favoritesHeader={favoriteEditor.header}
        favoritesMenu={favoriteEditor.menu}
        organizationHeader={libraryEditor.header}
        organizationControls={libraryEditor.controls}
        organizationModal={libraryEditor.modal}
        chooserItems={chooserSlot(chooser, false)}
        deviceSync={<View testID="tsx-device-sync" style={{ flex: 1 }}>{() => DeviceSync(deviceSync())}</View>}
        renderExitConfirmation={renderExitConfirmation}
        updates={renderUpdates?.()}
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
        renderCustomGroups={customGroupsChrome}
        renderRemoteEditor={remoteEditorChrome}
        renderSearchTitle={search.title}
        renderSearchControls={search.controls}
        renderSearchHint={search.hint}
        renderSearchHistory={search.history}
        renderSearchResults={search.results}
        renderVodBrowse={vodBrowseText}
        supportsSportsSchedule={true}
        supportsSportsDialogs={true}
        renderSports={sportsChrome}
        renderPlayBarHeader={playBarHeader}
        playBar={<View testID="tsx-play-bar-host" style={{ width: "100%" }}>{() => PlayBar(playBar())}</View>}
        playerPanel={<View testID="tsx-player-panel-host">{() => PlayerPanels(playerPanel())}</View>}
        renderPlayerStatus={playerStatusChrome}
        renderChannelPreview={channelPreviewChrome}
        renderPlayerInfo={playerInfoChrome}
        renderMultiviewControls={MultiviewControls}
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
        renderVodDetail={renderVodDetail}
        supportsRecordingSections={true}
        renderRecordings={recordingsChrome}
        primarySettingsOnly={true}
        supportsUiUpdates={uiUpdatesAvailable()}
        layout={layoutInUse()}
        layoutNotice={layoutNotice()}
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
