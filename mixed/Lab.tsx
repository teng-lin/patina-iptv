// Experimental screens are exercised separately from the desktop Settings build.
import { nativeModule } from "nsh";
import { Backup } from "./Backup";
import { CastPairing } from "./CastPairing";
import { GuideInspect } from "./GuideInspect";
import { GuideRepair } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { ParentalChrome } from "./Parental";
import { Playlists } from "./Playlists";
import { Recordings } from "./Recordings";
import { GameCheck, gameCheckFrame } from "./GameCheck";
import { MultiviewMenu } from "./Multiview";
import { PlayBar } from "./PlayBar";
import { PlayerPanels } from "./PlayerPanels";
import { Sports, sportsFrame } from "./Sports";
import { updatesFor } from "./Updates";
import { Wizard } from "./Wizard";
import { Toast, pictureMode } from "./Notifications";
import { searchChrome } from "./Search";
import type { SearchCommand } from "./native";
import { VodDetailInfo, vodFrame } from "./Vod";
import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { editorFor } from "./TextEditor";
import { MixedRoot, SettingsBridge, Settings, Pages } from "./Settings";

const {
  BackupPilot,
  CastPairingPilot,
  GuideInspectPilot,
  GuideRepairPilot,
  GuideSourcesPilot,
  MultiviewPilot,
  NativeCastPinInput,
  NativeParentalBody,
  NotificationsPilot,
  ParentalPilot,
  PlayBarPilot,
  PlayerPanelsPilot,
  PlaylistsPilot,
  RecordingsPilot,
  SearchPilot,
  UpdatesPilot,
  WizardPilot,
  NativeGuideGrid,
  NativeChannelList,
} = nativeModule<typeof import("./native")>("patina/desktop");
const [
  backupMain,
  castPairing,
  mainGuideRepair,
  mainPlaylists,
  parental,
  wizardMain,
  searchMain,
  searchPeer,
  searchPeer2,
  searchPeer3,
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
  mainGuideInspect,
  peerGuideInspect,
  peerGuideInspect2,
  peerGuideInspect3,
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
  WizardPilot.frame(0),
  SearchPilot.frame(0),
  SearchPilot.frame(1),
  SearchPilot.frame(2),
  SearchPilot.frame(3),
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
  GuideInspectPilot.frame(0),
  GuideInspectPilot.frame(1),
  GuideInspectPilot.frame(2),
  GuideInspectPilot.frame(3),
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
// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
mount(() => {
  const activate = (frame: ReturnType<typeof toast>) =>
    NotificationsPilot.activateToast(frame.surface, frame.mount, frame.revision);
  const trial = pictureMode(pictureModeTrial, NotificationsPilot);
  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  const [search, peerSearch, peerSearch2, peerSearch3] =
    [searchMain, searchPeer, searchPeer2, searchPeer3].map((frame) => searchChrome(frame, sendSearch));
  return (
    <>
      <Window id="tsx-root-mixed-screens-v1" open={false}>{null}</Window>
      <MixedRoot
        backup={<View testID="tsx-backup" style={{ flex: 1 }}>{() => Backup(backupMain())}</View>}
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
        searchTitle={search.title}
        searchControls={search.controls}
        searchHint={search.hint}
        searchHistory={search.history}
        searchResults={search.results}
        peerSearchTitle={peerSearch.title}
        peerSearchControls={peerSearch.controls}
        peerSearchHint={peerSearch.hint}
        peerSearchHistory={peerSearch.history}
        peerSearchResults={peerSearch.results}
        peerSearchTitle2={peerSearch2.title}
        peerSearchControls2={peerSearch2.controls}
        peerSearchHint2={peerSearch2.hint}
        peerSearchHistory2={peerSearch2.history}
        peerSearchResults2={peerSearch2.results}
        peerSearchTitle3={peerSearch3.title}
        peerSearchControls3={peerSearch3.controls}
        peerSearchHint3={peerSearch3.hint}
        peerSearchHistory3={peerSearch3.history}
        peerSearchResults3={peerSearch3.results}
        vodDetail={<View testID="tsx-vod-detail">{() => VodDetailInfo(vodMain())}</View>}
        sports={<View testID="tsx-sports" style={{flex:1}}>{() => Sports(sportsMain())}</View>}
        guideInspect={<View testID="tsx-guide-inspect">{() => GuideInspect(mainGuideInspect())}</View>}
        peerGuideInspect={<View testID="tsx-peer-guide-inspect">{() => GuideInspect(peerGuideInspect())}</View>}
        peerGuideInspect2={<View testID="tsx-peer-guide-inspect-2">{() => GuideInspect(peerGuideInspect2())}</View>}
        peerGuideInspect3={<View testID="tsx-peer-guide-inspect-3">{() => GuideInspect(peerGuideInspect3())}</View>}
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
