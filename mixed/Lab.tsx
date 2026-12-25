import { popupColors, screenSelection } from "./ScreenSlot";
// Full desktop Screens entry for packaged builds and headless TSX checks.
import { nativeModule } from "nsh";
import { renderBackup } from "./Backup";
import { CastPairing } from "./CastPairing";
import { customGroupsChrome } from "./CustomGroups";
import { DeviceSync } from "./DeviceSync";
import { GameCheck, gameCheckFrame } from "./GameCheck";
import { guideInspectChrome } from "./GuideInspect";
import { guideRepairChrome } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { menuChromeRenderers } from "./Menu";
import { pickerChromeRenderers } from "./PickerChrome";
import { missingFavoritesChrome } from "./MissingFavorites";
import { MultiviewControls, MultiviewMenu } from "./Multiview";
import { ParentalChrome } from "./Parental";
import { pipControlsChrome } from "./PipControls";
import { PlayBar, playBarHeader } from "./PlayBar";
import { PlayerPanels } from "./PlayerPanels";
import { playerInfoChrome } from "./PlayerInfo";
import { playerStatusChrome } from "./PlayerStatus";
import { channelPreviewChrome } from "./ChannelPreview";
import { playlistsHeaderChrome, playlistsModalChrome } from "./Playlists";
import { guideHeaderRenderers } from "./GuideHeader";
import { recordingsChrome } from "./Recordings";
import { withNews } from "./NewsRoute";
import { DesktopRail, railFrame } from "./Rail";
import { remoteEditorChrome } from "./RemoteEditor";
import { Confirmation } from "./Confirmation";
import { startupRecoveryChrome } from "./Recovery";
import { chooserSlot } from "./Chooser";
import { sportsChrome, sportsPreviewChrome, sportsRailChrome } from "./Sports";
import { updatesFor } from "./Updates";
import { uiUpdatesAvailable } from "./UiUpdates";
import { followLayoutChoice, layoutInUse, layoutNotice } from "./GuideGallery";
import { renderWizard } from "./Wizard";
import { organizationChrome } from "./Organization";
import { groupBrowserRenderer } from "./GroupBrowser";
import { favoritesChrome } from "./Favorites";
import { Toast, pictureMode } from "./Notifications";
import { searchChromeRenderers } from "./Search";
import type { GuideHeaderCommand, SearchCommand } from "./native";
import { renderVodDetail } from "./Vod";
import { vodBrowseText } from "./VodBrowse";
import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { MixedRoot, SettingsBridge, settingsRenderer } from "./Settings";

const {
  CatalogPilot, MediaCatalogPilot,
  CastPairingPilot,
  ChooserPilot,
  DeviceSyncPilot,
  DialogPilot,
  FavoritesPilot,
  GroupBrowserPilot,
  GuideHeaderPilot,
  RailPilot,
  GuideSourcesPilot,
  MultiviewPilot,
  NativeCastPinInput,
  NativeParentalBody,
  NotificationsPilot,
  OrganizationPilot,
  ParentalPilot,
  PlayBarPilot,
  PlayerPanelsPilot,
  SearchPilot,
  UpdatesPilot,
  NativeGuideGrid,
  NativeChannelList,
} = nativeModule<typeof import("./native")>("patina/desktop");
const [
  channelCatalog, mediaCatalog,
  castPairing,
  deviceSyncMain,
  parental,
  favoritesMain, favoritesPeer, favoritesPeer2, favoritesPeer3,
  organizationMain, organizationPeer, organizationPeer2, organizationPeer3,
  chooserMain, leaveMain, chooserPeer, leavePeer,
  chooserPeer2, leavePeer2, chooserPeer3, leavePeer3,
  guideHeaderMain,
  guideHeaderPeer,
  guideHeaderPeer2,
  guideHeaderPeer3,
  groupsMain, groupsPeer, groupsPeer2, groupsPeer3,
  updates,
  peerUpdates,
  peerUpdates2,
  peerUpdates3,
  quitDialog,
  recoveryDialog,
  gameCheckMain,
  toast,
  peerToast,
  peerToast2,
  peerToast3,
  rateMatchWarning,
  pictureModeTrial,
  mainGuideSources,
  peerGuideSources,
  peerGuideSources2,
  peerGuideSources3,
  multiview,
  playBarMain,
  playBarPeer,
  playBarPeer2,
  playBarPeer3,
  mainPlayerPanel,
  peerPlayerPanel,
  peerPlayerPanel2,
  peerPlayerPanel3,
  main,
  peer,
  peer2,
  peer3,
  mainRail,
  peerRail,
  peerRail2,
  peerRail3,
] = await Promise.all([
  CatalogPilot.frame(0), MediaCatalogPilot.frame(0),
  CastPairingPilot.frame(),
  DeviceSyncPilot.frame(0),
  ParentalPilot.frame(),
  FavoritesPilot.frame(0), FavoritesPilot.frame(1),
  FavoritesPilot.frame(2), FavoritesPilot.frame(3),
  OrganizationPilot.frame(0), OrganizationPilot.frame(1), OrganizationPilot.frame(2), OrganizationPilot.frame(3),
  ChooserPilot.frame(0, false), ChooserPilot.frame(0, true),
  ChooserPilot.frame(1, false), ChooserPilot.frame(1, true),
  ChooserPilot.frame(2, false), ChooserPilot.frame(2, true),
  ChooserPilot.frame(3, false), ChooserPilot.frame(3, true),
  GuideHeaderPilot.frame(0),
  GuideHeaderPilot.frame(1),
  GuideHeaderPilot.frame(2),
  GuideHeaderPilot.frame(3),
  GroupBrowserPilot.frame(0), GroupBrowserPilot.frame(1), GroupBrowserPilot.frame(2), GroupBrowserPilot.frame(3),
  UpdatesPilot.frame(0),
  UpdatesPilot.frame(1),
  UpdatesPilot.frame(2),
  UpdatesPilot.frame(3),
  DialogPilot.quitFrame(),
  DialogPilot.recoveryFrame(),
  gameCheckFrame(),
  NotificationsPilot.toast(0),
  NotificationsPilot.toast(1),
  NotificationsPilot.toast(2),
  NotificationsPilot.toast(3),
  NotificationsPilot.warning(),
  NotificationsPilot.trial(),
  GuideSourcesPilot.frame(0),
  GuideSourcesPilot.frame(1),
  GuideSourcesPilot.frame(2),
  GuideSourcesPilot.frame(3),
  MultiviewPilot.frame(),
  PlayBarPilot.frame(0),
  PlayBarPilot.frame(1),
  PlayBarPilot.frame(2),
  PlayBarPilot.frame(3),
  PlayerPanelsPilot.frame(0),
  PlayerPanelsPilot.frame(1),
  PlayerPanelsPilot.frame(2),
  PlayerPanelsPilot.frame(3),
  SettingsBridge.frame(0),
  SettingsBridge.frame(1),
  SettingsBridge.frame(2),
  SettingsBridge.frame(3),
  railFrame(0),
  railFrame(1),
  railFrame(2),
  railFrame(3),
]);
// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
mount(() => {
  followLayoutChoice(main);
  const selectedScreens = screenSelection();
  const [org, orgPeer, orgPeer2, orgPeer3] = [organizationMain, organizationPeer, organizationPeer2, organizationPeer3].map((read) => organizationChrome(read, OrganizationPilot));
  const sendGuideHeader = (command: GuideHeaderCommand) => GuideHeaderPilot.send(command);
  const guideHeader = guideHeaderRenderers(
    [guideHeaderMain, guideHeaderPeer, guideHeaderPeer2, guideHeaderPeer3],
    sendGuideHeader,
    [mainRail, peerRail, peerRail2, peerRail3],
    command => RailPilot.navigate(command),
    { channels: channelCatalog, media: mediaCatalog },
  );
  const activate = (frame: ReturnType<typeof toast>) =>
    NotificationsPilot.activateToast(frame.surface, frame.mount, frame.revision);
  const trial = pictureMode(pictureModeTrial, NotificationsPilot);
  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  const menu = menuChromeRenderers();
  const groups = groupBrowserRenderer([groupsMain, groupsPeer, groupsPeer2, groupsPeer3]);
  const guidePicker = pickerChromeRenderers(true);
  const channelPicker = pickerChromeRenderers(false);
  const search = searchChromeRenderers(sendSearch);
  const [favorites, peerFavorites, peerFavorites2, peerFavorites3] =
    [favoritesMain, favoritesPeer, favoritesPeer2, favoritesPeer3].map(favoritesChrome);
  return (
    <>
      <Window id="tsx-root-mixed-screens-v1" open={false}>{null}</Window>
      <MixedRoot
        customSurfaces={withNews(selectedScreens())}
        renderBackup={renderBackup}
        renderCustomGroups={customGroupsChrome}
        deviceSync={<View testID="tsx-device-sync" style={{ flex: 1 }}>{() => DeviceSync(deviceSyncMain())}</View>}
        castPairing={
          <View testID="tsx-cast-pairing">
            {() =>
              CastPairing(
                castPairing(),
                <NativeCastPinInput />,
                (mount, revision) => CastPairingPilot.cancel(mount, revision),
                (mount, revision) => CastPairingPilot.submit(mount, revision),
              )
            }
          </View>
        }
        parental={
          <View testID="tsx-parental" style={{ flex: 1 }}>
            {() =>
              ParentalChrome(
                parental(),
                <NativeParentalBody />,
                (mount, revision) => ParentalPilot.cancel(mount, revision),
              )
            }
          </View>
        }
        renderGuideRepair={guideRepairChrome}
        renderPlaylists={playlistsHeaderChrome}
        renderPlaylistsModal={playlistsModalChrome}
        renderWizard={renderWizard}
        renderGuideAssignTitle={guidePicker.title}
        renderGuideAssignActions={guidePicker.actions}
        renderChannelPickerTitle={channelPicker.title}
        renderChannelPickerActions={channelPicker.actions}
        favoritesHeader={favorites.header}
        favoritesMenu={favorites.menu}
        peerFavoritesHeader={peerFavorites.header}
        peerFavoritesMenu={peerFavorites.menu}
        peerFavoritesHeader2={peerFavorites2.header}
        peerFavoritesMenu2={peerFavorites2.menu}
        peerFavoritesHeader3={peerFavorites3.header}
        peerFavoritesMenu3={peerFavorites3.menu}
        organizationHeader={org.header}
        organizationControls={org.controls}
        organizationModal={org.modal}
        peerOrganizationHeader={orgPeer.header}
        peerOrganizationControls={orgPeer.controls}
        peerOrganizationModal={orgPeer.modal}
        peerOrganizationHeader2={orgPeer2.header}
        peerOrganizationControls2={orgPeer2.controls}
        peerOrganizationModal2={orgPeer2.modal}
        peerOrganizationHeader3={orgPeer3.header}
        peerOrganizationControls3={orgPeer3.controls}
        peerOrganizationModal3={orgPeer3.modal}
        chooserItems={chooserSlot(chooserMain, false)}
        leaveItems={chooserSlot(leaveMain, true)}
        peerChooserItems={chooserSlot(chooserPeer, false)}
        peerLeaveItems={chooserSlot(leavePeer, true)}
        peerChooserItems2={chooserSlot(chooserPeer2, false)}
        peerLeaveItems2={chooserSlot(leavePeer2, true)}
        peerChooserItems3={chooserSlot(chooserPeer3, false)}
        peerLeaveItems3={chooserSlot(leavePeer3, true)}
        renderGuideHeader={guideHeader.header}
        renderGuideLineup={guideHeader.lineup}
        renderGuideRuler={guideHeader.ruler}
        renderGuideEmpty={guideHeader.empty}
        renderMenu={menu.menu}
        renderGroupBrowser={groups()}
        popupColors={popupColors()}
        renderPlaylistMenu={menu.playlistMenu}
        renderDescription={menu.description}
        renderSearchTitle={search.title}
        renderSearchControls={search.controls}
        renderSearchHint={search.hint}
        renderSearchHistory={search.history}
        renderSearchResults={search.results}
        renderVodBrowse={vodBrowseText}
        renderVodDetail={renderVodDetail}
        supportsSportsSchedule={true}
        supportsSportsDialogs={true}
        renderSports={sportsChrome}
        renderSportsPreview={sportsPreviewChrome}
        renderSportsRail={sportsRailChrome}
        renderGuideInspect={guideInspectChrome}
        renderMissingFavoritesBanner={missingFavoritesChrome}
        renderPlayerStatus={playerStatusChrome}
        renderChannelPreview={channelPreviewChrome}
        renderPlayerInfo={playerInfoChrome}
        supportsPipSoundBadge={true}
        renderPipControls={pipControlsChrome}
        guideSources={<View testID="tsx-guide-sources">{() => GuideSourcesHeader(mainGuideSources())}</View>}
        guideSourcesModal={<View testID="tsx-guide-sources-modal" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(mainGuideSources())}</View>}
        peerGuideSources={<View testID="tsx-peer-guide-sources">{() => GuideSourcesHeader(peerGuideSources())}</View>}
        peerGuideSourcesModal={<View testID="tsx-peer-guide-sources-modal" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(peerGuideSources())}</View>}
        peerGuideSources2={<View testID="tsx-peer-guide-sources-2">{() => GuideSourcesHeader(peerGuideSources2())}</View>}
        peerGuideSourcesModal2={<View testID="tsx-peer-guide-sources-modal-2" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(peerGuideSources2())}</View>}
        peerGuideSources3={<View testID="tsx-peer-guide-sources-3">{() => GuideSourcesHeader(peerGuideSources3())}</View>}
        peerGuideSourcesModal3={<View testID="tsx-peer-guide-sources-modal-3" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(peerGuideSources3())}</View>}
        supportsRecordingSections={true}
        renderRecordings={recordingsChrome}
        renderMultiviewControls={MultiviewControls}
        multiviewMenu={<View testID="tsx-multiview-menu">{() => MultiviewMenu(multiview())}</View>}
        renderPlayBarHeader={playBarHeader}
        playBar={<View style={{width:"100%"}}>{() => PlayBar(playBarMain())}</View>}
        peerPlayBar={<View style={{width:"100%"}}>{() => PlayBar(playBarPeer())}</View>}
        peerPlayBar2={<View style={{width:"100%"}}>{() => PlayBar(playBarPeer2())}</View>}
        peerPlayBar3={<View style={{width:"100%"}}>{() => PlayBar(playBarPeer3())}</View>}
        playerPanel={<View>{() => PlayerPanels(mainPlayerPanel())}</View>}
        peerPlayerPanel={<View>{() => PlayerPanels(peerPlayerPanel())}</View>}
        peerPlayerPanel2={<View>{() => PlayerPanels(peerPlayerPanel2())}</View>}
        peerPlayerPanel3={<View>{() => PlayerPanels(peerPlayerPanel3())}</View>}
        updates={<View testID="tsx-update-panel" style={{flex:1,width:"100%"}}>{updatesFor(updates)}</View>}
        peerUpdates={<View testID="tsx-update-panel-1" style={{flex:1,width:"100%"}}>{updatesFor(peerUpdates)}</View>}
        peerUpdates2={<View testID="tsx-update-panel-2" style={{flex:1,width:"100%"}}>{updatesFor(peerUpdates2)}</View>}
        peerUpdates3={<View testID="tsx-update-panel-3" style={{flex:1,width:"100%"}}>{updatesFor(peerUpdates3)}</View>}
        renderRemoteEditor={remoteEditorChrome}
        gameCheck={<View testID="tsx-game-check" style={{ position: "absolute", left: 0, right: 0, top: 0, bottom: 0, pointerEvents: "box-none" }}>{() => GameCheck(gameCheckMain())}</View>}
        toast={<View testID="tsx-toast-host" style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(toast(), activate)}</View>}
        peerToast={<View style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(peerToast(), activate)}</View>}
        peerToast2={<View style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(peerToast2(), activate)}</View>}
        peerToast3={<View style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(peerToast3(), activate)}</View>}
        rateMatchWarning={<View style={{maxWidth: "100%", pointerEvents: "none"}}>{() => Toast(rateMatchWarning())}</View>}
        pictureModeTrial={<View testID="tsx-rate-match" style={{width: "100%", alignItems: "center", pointerEvents: "box-none"}}>{trial}</View>}
        guide={<NativeGuideGrid />}
        channels={<NativeChannelList />}
        quitDialog={<View>{() => Confirmation(quitDialog(), DialogPilot.sendQuit)}</View>}
        recoveryDialog={<View>{() => Confirmation(recoveryDialog(), DialogPilot.sendRecovery)}</View>}
        renderStartupRecovery={startupRecoveryChrome}
        rail={<DesktopRail frame={mainRail} sources={{ channels: channelCatalog, media: mediaCatalog }} selection={selectedScreens} guide={guideHeaderMain} />}
        peerRail={<DesktopRail frame={peerRail} selection={selectedScreens} guide={guideHeaderPeer} />}
        peerRail2={<DesktopRail frame={peerRail2} selection={selectedScreens} guide={guideHeaderPeer2} />}
        peerRail3={<DesktopRail frame={peerRail3} selection={selectedScreens} guide={guideHeaderPeer3} />}
        supportsUiUpdates={uiUpdatesAvailable()}
        layout={layoutInUse()}
        layoutNotice={layoutNotice()}
        renderSettings={settingsRenderer([main, peer, peer2, peer3])}
      />
    </>
  );
});
