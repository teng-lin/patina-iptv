// Experimental screens are exercised separately from the desktop Settings build.
import { nativeModule } from "nsh";
import { Backup } from "./Backup";
import { CastPairing } from "./CastPairing";
import { CustomGroups, customGroupsFrame } from "./CustomGroups";
import { GameCheck, gameCheckFrame } from "./GameCheck";
import { guideInspectChrome } from "./GuideInspect";
import { GuideRepair } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { MultiviewMenu } from "./Multiview";
import { ParentalChrome } from "./Parental";
import { pickerChrome } from "./PickerChrome";
import { PlayBar } from "./PlayBar";
import { PlayerPanels } from "./PlayerPanels";
import { Playlists } from "./Playlists";
import { Recordings } from "./Recordings";
import { RemoteEditor } from "./RemoteEditor";
import { Sports, sportsFrame } from "./Sports";
import { updatesFor } from "./Updates";
import { Wizard } from "./Wizard";
import { Toast, pictureMode } from "./Notifications";
import { searchChromeRenderers } from "./Search";
import type { SearchCommand } from "./native";
import { VodDetailInfo, vodFrame } from "./Vod";
import { vodBrowseText } from "./VodBrowse";
import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { editorFor } from "./TextEditor";
import { MixedRoot, SettingsBridge, Settings, Pages } from "./Settings";

const {
  BackupPilot,
  CastPairingPilot,
  GuideRepairPilot,
  GuideSourcesPilot,
  MultiviewPilot,
  NativeCastPinInput,
  NativeParentalBody,
  NotificationsPilot,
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
  mainGuideRepair,
  mainPlaylists,
  parental,
  remoteEditor,
  wizardMain,
  updates,
  peerUpdates,
  peerUpdates2,
  peerUpdates3,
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
] = await Promise.all([
  BackupPilot.frame(0),
  CastPairingPilot.frame(),
  GuideRepairPilot.frame(0),
  PlaylistsPilot.frame(0),
  ParentalPilot.frame(),
  RemoteEditorPilot.frame(),
  WizardPilot.frame(0),
  UpdatesPilot.frame(0),
  UpdatesPilot.frame(1),
  UpdatesPilot.frame(2),
  UpdatesPilot.frame(3),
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
]);
const guidePickerFrames = await Promise.all([0, 1, 2, 3].map(surface => PickerChrome.guideFrame(surface)));
const channelPickerFrames = await Promise.all([0, 1, 2, 3].map(surface => PickerChrome.channelFrame(surface)));
// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
mount(() => {
  const activate = (frame: ReturnType<typeof toast>) =>
    NotificationsPilot.activateToast(frame.surface, frame.mount, frame.revision);
  const trial = pictureMode(pictureModeTrial, NotificationsPilot);
  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  const guidePickers = guidePickerFrames.map(frame => pickerChrome(frame, true));
  const channelPickers = channelPickerFrames.map(frame => pickerChrome(frame, false));
  const search = searchChromeRenderers(sendSearch);
  return (
    <>
      <Window id="tsx-root-mixed-screens-v1" open={false}>{null}</Window>
      <MixedRoot
        backup={<View testID="tsx-backup" style={{ flex: 1 }}>{() => Backup(backupMain())}</View>}
        customGroups={<View>{() => CustomGroups(customGroups())}</View>}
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
        playlists={<View testID="tsx-playlists" style={{ flex: 1, width: "100%" }}>{() => Playlists(mainPlaylists())}</View>}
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
        renderSearchTitle={search.title}
        renderSearchControls={search.controls}
        renderSearchHint={search.hint}
        renderSearchHistory={search.history}
        renderSearchResults={search.results}
        renderVodBrowse={vodBrowseText}
        vodDetail={<View testID="tsx-vod-detail">{() => VodDetailInfo(vodMain())}</View>}
        sports={<View testID="tsx-sports" style={{ width: "100%" }}>{() => Sports(sportsMain())}</View>}
        renderGuideInspect={guideInspectChrome}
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
        settings={<View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(main, SettingsBridge, Settings, Pages)}</View>}
        peerSettings={<View testID="tsx-peer" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer, SettingsBridge, Settings, Pages)}</View>}
        peerSettings2={<View testID="tsx-peer-2" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer2, SettingsBridge, Settings, Pages)}</View>}
        peerSettings3={<View testID="tsx-peer-3" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer3, SettingsBridge, Settings, Pages)}</View>}
      />
    </>
  );
});
