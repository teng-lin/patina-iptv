// Experimental screens are exercised separately from the desktop Settings build.
import { nativeModule } from "nsh";
import { Backup } from "./Backup";
import { CastPairing } from "./CastPairing";
import { CustomGroups, customGroupsFrame } from "./CustomGroups";
import { DeviceSync } from "./DeviceSync";
import { GameCheck, gameCheckFrame } from "./GameCheck";
import { guideInspectChrome } from "./GuideInspect";
import { GuideRepair } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { DescriptionBody, MenuBody } from "./Menu";
import { missingFavoritesChrome } from "./MissingFavorites";
import { MultiviewMenu } from "./Multiview";
import { ParentalChrome } from "./Parental";
import { pickerChrome } from "./PickerChrome";
import { PlayBar } from "./PlayBar";
import { PlayerPanels } from "./PlayerPanels";
import { PlaylistsHeader, PlaylistsModal } from "./Playlists";
import { guideHeaderChrome } from "./GuideHeader";
import { Recordings } from "./Recordings";
import { Rail, railFrame } from "./Rail";
import { RemoteEditor } from "./RemoteEditor";
import { Confirmation } from "./Confirmation";
import { chooserSlot } from "./Chooser";
import { Sports, sportsFrame } from "./Sports";
import { updatesFor } from "./Updates";
import { Wizard } from "./Wizard";
import { organizationChrome } from "./Organization";
import { favoritesChrome } from "./Favorites";
import { Toast, pictureMode } from "./Notifications";
import { searchChromeRenderers } from "./Search";
import type { DescriptionCommand, GuideHeaderCommand, MenuCommand, SearchCommand } from "./native";
import { VodDetailInfo, vodFrame } from "./Vod";
import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { editorFor } from "./TextEditor";
import { MixedRoot, SettingsBridge, Settings, Pages } from "./Settings";

const {
  BackupPilot,
  CastPairingPilot,
  ChooserPilot,
  DeviceSyncPilot,
  DialogPilot,
  FavoritesPilot,
  GuideHeaderPilot,
  GuideRepairPilot,
  GuideSourcesPilot,
  MenuPilot,
  MultiviewPilot,
  NativeCastPinInput,
  NativeParentalBody,
  NotificationsPilot,
  OrganizationPilot,
  ParentalPilot,
  PickerChrome,
  PlayBarPilot,
  PlayerPanelsPilot,
  PlaylistsPilot,
  RecordingsPilot,
  RemoteEditorPilot,
  SearchPilot,
  UpdatesPilot,
  WizardPilot,
  NativeGuideGrid,
  NativeChannelList,
} = nativeModule<typeof import("./native")>("patina/desktop");
const customGroups = await customGroupsFrame();
const [
  backupMain,
  castPairing,
  deviceSyncMain,
  mainGuideRepair,
  mainPlaylists,
  parental,
  remoteEditor,
  wizardMain,
  favoritesMain, favoritesPeer, favoritesPeer2, favoritesPeer3,
  organizationMain, organizationPeer, organizationPeer2, organizationPeer3,
  chooserMain, leaveMain, chooserPeer, leavePeer,
  chooserPeer2, leavePeer2, chooserPeer3, leavePeer3,
  guideHeaderMain,
  guideHeaderPeer,
  guideHeaderPeer2,
  guideHeaderPeer3,
  menuMain,
  menuPeer,
  menuPeer2,
  menuPeer3,
  playlistMenuMain,
  playlistMenuPeer,
  playlistMenuPeer2,
  playlistMenuPeer3,
  descriptionMain,
  descriptionPeer,
  descriptionPeer2,
  descriptionPeer3,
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
  sportsMain,
  vodMain,
  mainGuideSources,
  peerGuideSources,
  peerGuideSources2,
  peerGuideSources3,
  multiview,
  playBarMain,
  playBarPeer,
  playBarPeer2,
  playBarPeer3,
  mainRecordings,
  peerRecordings,
  peerRecordings2,
  peerRecordings3,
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
  BackupPilot.frame(0),
  CastPairingPilot.frame(),
  DeviceSyncPilot.frame(0),
  GuideRepairPilot.frame(0),
  PlaylistsPilot.frame(0),
  ParentalPilot.frame(),
  RemoteEditorPilot.frame(),
  WizardPilot.frame(0),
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
  MenuPilot.menuFrame(0),
  MenuPilot.menuFrame(1),
  MenuPilot.menuFrame(2),
  MenuPilot.menuFrame(3),
  MenuPilot.playlistMenuFrame(0),
  MenuPilot.playlistMenuFrame(1),
  MenuPilot.playlistMenuFrame(2),
  MenuPilot.playlistMenuFrame(3),
  MenuPilot.descriptionFrame(0),
  MenuPilot.descriptionFrame(1),
  MenuPilot.descriptionFrame(2),
  MenuPilot.descriptionFrame(3),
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
  sportsFrame(0),
  vodFrame(0),
  GuideSourcesPilot.frame(0),
  GuideSourcesPilot.frame(1),
  GuideSourcesPilot.frame(2),
  GuideSourcesPilot.frame(3),
  MultiviewPilot.frame(),
  PlayBarPilot.frame(0),
  PlayBarPilot.frame(1),
  PlayBarPilot.frame(2),
  PlayBarPilot.frame(3),
  RecordingsPilot.frame(0),
  RecordingsPilot.frame(1),
  RecordingsPilot.frame(2),
  RecordingsPilot.frame(3),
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
const guidePickerFrames = await Promise.all([0, 1, 2, 3].map(surface => PickerChrome.guideFrame(surface)));
const channelPickerFrames = await Promise.all([0, 1, 2, 3].map(surface => PickerChrome.channelFrame(surface)));
// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
mount(() => {
  const [org, orgPeer, orgPeer2, orgPeer3] = [organizationMain, organizationPeer, organizationPeer2, organizationPeer3].map((read) => organizationChrome(read, OrganizationPilot));
  const sendGuideHeader = (command: GuideHeaderCommand) => GuideHeaderPilot.send(command);
  const [guideHeader, peerGuideHeader, peerGuideHeader2, peerGuideHeader3] =
    [guideHeaderMain, guideHeaderPeer, guideHeaderPeer2, guideHeaderPeer3].map((frame) =>
      guideHeaderChrome(frame, sendGuideHeader),
    );
  const activate = (frame: ReturnType<typeof toast>) =>
    NotificationsPilot.activateToast(frame.surface, frame.mount, frame.revision);
  const trial = pictureMode(pictureModeTrial, NotificationsPilot);
  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  const sendMenu = (command: MenuCommand) => MenuPilot.sendMenu(command);
  const sendPlaylistMenu = (command: MenuCommand) => MenuPilot.sendPlaylistMenu(command);
  const recordDescription = (command: DescriptionCommand) => MenuPilot.recordDescription(command);
  const guidePickers = guidePickerFrames.map(frame => pickerChrome(frame, true));
  const channelPickers = channelPickerFrames.map(frame => pickerChrome(frame, false));
  const search = searchChromeRenderers(sendSearch);
  const [favorites, peerFavorites, peerFavorites2, peerFavorites3] =
    [favoritesMain, favoritesPeer, favoritesPeer2, favoritesPeer3].map(favoritesChrome);
  return (
    <>
      <Window id="tsx-root-mixed-screens-v1" open={false}>{null}</Window>
      <MixedRoot
        backup={<View testID="tsx-backup" style={{ flex: 1 }}>{() => Backup(backupMain())}</View>}
        customGroups={<View>{() => CustomGroups(customGroups())}</View>}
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
        guideRepair={<View testID="tsx-guide-repair" style={{ width: "100%" }}>{() => GuideRepair(mainGuideRepair())}</View>}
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
        playlists={<View testID="tsx-playlists" style={{ width: "100%" }}>{() => PlaylistsHeader(mainPlaylists())}</View>}
        playlistsModal={<View testID="tsx-playlists-modal" style={{ flex: 1, pointerEvents: "box-none" }}>{() => PlaylistsModal(mainPlaylists())}</View>}
        wizard={<View testID="tsx-wizard" style={{ flex: 1 }}>{() => Wizard(wizardMain())}</View>}
        guideAssignTitle={guidePickers[0].title}
        guideAssignActions={guidePickers[0].actions}
        guideAssignPeerTitle={guidePickers[1].title}
        guideAssignPeerActions={guidePickers[1].actions}
        guideAssignPeer2Title={guidePickers[2].title}
        guideAssignPeer2Actions={guidePickers[2].actions}
        guideAssignPeer3Title={guidePickers[3].title}
        guideAssignPeer3Actions={guidePickers[3].actions}
        channelPickerTitle={channelPickers[0].title}
        channelPickerActions={channelPickers[0].actions}
        channelPickerPeerTitle={channelPickers[1].title}
        channelPickerPeerActions={channelPickers[1].actions}
        channelPickerPeer2Title={channelPickers[2].title}
        channelPickerPeer2Actions={channelPickers[2].actions}
        channelPickerPeer3Title={channelPickers[3].title}
        channelPickerPeer3Actions={channelPickers[3].actions}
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
        guideHeaderDetails={guideHeader.details}
        guideRulerLabel={guideHeader.ruler}
        guideEmptyState={guideHeader.empty}
        peerGuideHeaderDetails={peerGuideHeader.details}
        peerGuideRulerLabel={peerGuideHeader.ruler}
        peerGuideEmptyState={peerGuideHeader.empty}
        peerGuideHeaderDetails2={peerGuideHeader2.details}
        peerGuideRulerLabel2={peerGuideHeader2.ruler}
        peerGuideEmptyState2={peerGuideHeader2.empty}
        peerGuideHeaderDetails3={peerGuideHeader3.details}
        peerGuideRulerLabel3={peerGuideHeader3.ruler}
        peerGuideEmptyState3={peerGuideHeader3.empty}
        menu={<View testID="tsx-menu" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(menuMain(), sendMenu)}</View>}
        playlistMenu={<View testID="tsx-playlist-menu" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(playlistMenuMain(), sendPlaylistMenu)}</View>}
        description={<View testID="tsx-description" style={{ width: "100%" }}>{() => DescriptionBody(descriptionMain(), recordDescription)}</View>}
        peerMenu={<View testID="tsx-peer-menu" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(menuPeer(), sendMenu)}</View>}
        peerPlaylistMenu={<View testID="tsx-peer-playlist-menu" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(playlistMenuPeer(), sendPlaylistMenu)}</View>}
        peerDescription={<View testID="tsx-peer-description" style={{ width: "100%" }}>{() => DescriptionBody(descriptionPeer(), recordDescription)}</View>}
        peerMenu2={<View testID="tsx-peer-menu-2" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(menuPeer2(), sendMenu)}</View>}
        peerPlaylistMenu2={<View testID="tsx-peer-playlist-menu-2" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(playlistMenuPeer2(), sendPlaylistMenu)}</View>}
        peerDescription2={<View testID="tsx-peer-description-2" style={{ width: "100%" }}>{() => DescriptionBody(descriptionPeer2(), recordDescription)}</View>}
        peerMenu3={<View testID="tsx-peer-menu-3" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(menuPeer3(), sendMenu)}</View>}
        peerPlaylistMenu3={<View testID="tsx-peer-playlist-menu-3" style={{ flex: 1, minHeight: 0 }}>{() => MenuBody(playlistMenuPeer3(), sendPlaylistMenu)}</View>}
        peerDescription3={<View testID="tsx-peer-description-3" style={{ width: "100%" }}>{() => DescriptionBody(descriptionPeer3(), recordDescription)}</View>}
        renderSearchTitle={search.title}
        renderSearchControls={search.controls}
        renderSearchHint={search.hint}
        renderSearchHistory={search.history}
        renderSearchResults={search.results}
        vodDetail={<View testID="tsx-vod-detail">{() => VodDetailInfo(vodMain())}</View>}
        sports={<View testID="tsx-sports" style={{flex:1}}>{() => Sports(sportsMain())}</View>}
        renderGuideInspect={guideInspectChrome}
        renderMissingFavoritesBanner={missingFavoritesChrome}
        guideSources={<View testID="tsx-guide-sources">{() => GuideSourcesHeader(mainGuideSources())}</View>}
        guideSourcesModal={<View testID="tsx-guide-sources-modal" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(mainGuideSources())}</View>}
        peerGuideSources={<View testID="tsx-peer-guide-sources">{() => GuideSourcesHeader(peerGuideSources())}</View>}
        peerGuideSourcesModal={<View testID="tsx-peer-guide-sources-modal" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(peerGuideSources())}</View>}
        peerGuideSources2={<View testID="tsx-peer-guide-sources-2">{() => GuideSourcesHeader(peerGuideSources2())}</View>}
        peerGuideSourcesModal2={<View testID="tsx-peer-guide-sources-modal-2" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(peerGuideSources2())}</View>}
        peerGuideSources3={<View testID="tsx-peer-guide-sources-3">{() => GuideSourcesHeader(peerGuideSources3())}</View>}
        peerGuideSourcesModal3={<View testID="tsx-peer-guide-sources-modal-3" style={{ flex: 1, pointerEvents: "box-none" }}>{() => GuideSourcesModal(peerGuideSources3())}</View>}
        multiviewMenu={<View testID="tsx-multiview-menu">{() => MultiviewMenu(multiview())}</View>}
        playBar={<View style={{width:"100%"}}>{() => PlayBar(playBarMain())}</View>}
        peerPlayBar={<View style={{width:"100%"}}>{() => PlayBar(playBarPeer())}</View>}
        peerPlayBar2={<View style={{width:"100%"}}>{() => PlayBar(playBarPeer2())}</View>}
        peerPlayBar3={<View style={{width:"100%"}}>{() => PlayBar(playBarPeer3())}</View>}
        recordings={<View testID="tsx-recordings">{() => Recordings(mainRecordings())}</View>}
        peerRecordings={<View testID="tsx-peer-recordings">{() => Recordings(peerRecordings())}</View>}
        peerRecordings2={<View testID="tsx-peer-recordings-2">{() => Recordings(peerRecordings2())}</View>}
        peerRecordings3={<View testID="tsx-peer-recordings-3">{() => Recordings(peerRecordings3())}</View>}
        playerPanel={<View>{() => PlayerPanels(mainPlayerPanel())}</View>}
        peerPlayerPanel={<View>{() => PlayerPanels(peerPlayerPanel())}</View>}
        peerPlayerPanel2={<View>{() => PlayerPanels(peerPlayerPanel2())}</View>}
        peerPlayerPanel3={<View>{() => PlayerPanels(peerPlayerPanel3())}</View>}
        updates={<View testID="tsx-update-panel" style={{flex:1,width:"100%"}}>{updatesFor(updates)}</View>}
        peerUpdates={<View testID="tsx-update-panel-1" style={{flex:1,width:"100%"}}>{updatesFor(peerUpdates)}</View>}
        peerUpdates2={<View testID="tsx-update-panel-2" style={{flex:1,width:"100%"}}>{updatesFor(peerUpdates2)}</View>}
        peerUpdates3={<View testID="tsx-update-panel-3" style={{flex:1,width:"100%"}}>{updatesFor(peerUpdates3)}</View>}
        remoteEditor={
          <View testID="tsx-remote-editor-host" style={{ flex: 1 }}>
            {() => RemoteEditor(remoteEditor(), (cmd) => RemoteEditorPilot.send(cmd))}
          </View>
        }
        gameCheck={<View testID="tsx-game-check" style={{ position: "absolute", left: 0, right: 0, top: 0, bottom: 0, pointerEvents: "box-none" }}>{() => GameCheck(gameCheckMain())}</View>}
        toast={<View style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(toast(), activate)}</View>}
        peerToast={<View style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(peerToast(), activate)}</View>}
        peerToast2={<View style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(peerToast2(), activate)}</View>}
        peerToast3={<View style={{maxWidth: "100%", pointerEvents: "box-none"}}>{() => Toast(peerToast3(), activate)}</View>}
        rateMatchWarning={<View style={{maxWidth: "100%", pointerEvents: "none"}}>{() => Toast(rateMatchWarning())}</View>}
        pictureModeTrial={<View testID="tsx-rate-match" style={{width: "100%", alignItems: "center", pointerEvents: "box-none"}}>{trial}</View>}
        guide={<NativeGuideGrid />}
        channels={<NativeChannelList />}
        quitDialog={<View>{() => Confirmation(quitDialog(), DialogPilot.sendQuit)}</View>}
        recoveryDialog={<View>{() => Confirmation(recoveryDialog(), DialogPilot.sendRecovery)}</View>}
        rail={<View style={{ flex: 1 }}>{() => Rail(mainRail())}</View>}
        peerRail={<View style={{ flex: 1 }}>{() => Rail(peerRail())}</View>}
        peerRail2={<View style={{ flex: 1 }}>{() => Rail(peerRail2())}</View>}
        peerRail3={<View style={{ flex: 1 }}>{() => Rail(peerRail3())}</View>}
        settings={<View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(main, SettingsBridge, Settings, Pages)}</View>}
        peerSettings={<View testID="tsx-peer" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer, SettingsBridge, Settings, Pages)}</View>}
        peerSettings2={<View testID="tsx-peer-2" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer2, SettingsBridge, Settings, Pages)}</View>}
        peerSettings3={<View testID="tsx-peer-3" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer3, SettingsBridge, Settings, Pages)}</View>}
      />
    </>
  );
});
