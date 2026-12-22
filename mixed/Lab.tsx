// Experimental screens are exercised separately from the desktop Settings build.
import { nativeModule } from "nsh";
import { Backup } from "./Backup";
import { CustomGroups, customGroupsFrame } from "./CustomGroups";
import { GuideInspect } from "./GuideInspect";
import { GuideRepair } from "./GuideRepair";
import { GuideSourcesHeader, GuideSourcesModal } from "./GuideSources";
import { pickerChrome } from "./PickerChrome";
import { PlaylistsHeader, PlaylistsModal } from "./Playlists";
import { Recordings } from "./Recordings";
import { RemoteEditor } from "./RemoteEditor";
import { Sports, sportsFrame } from "./Sports";
import { Updates } from "./Updates";
import { Wizard } from "./Wizard";
import { searchChrome } from "./Search";
import type { SearchCommand } from "./native";
import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { editorFor } from "./TextEditor";
import { MixedRoot, SettingsBridge, Settings, Pages } from "./Settings";

const {
  BackupPilot,
  GuideInspectPilot,
  GuideRepairPilot,
  GuideSourcesPilot,
  PickerChrome,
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
  mainGuideRepair,
  mainPlaylists,
  remoteEditor,
  wizardMain,
  searchMain,
  searchPeer,
  searchPeer2,
  searchPeer3,
  updatesNotes,
  sportsMain,
  mainGuideInspect,
  peerGuideInspect,
  peerGuideInspect2,
  peerGuideInspect3,
  mainGuideSources,
  peerGuideSources,
  peerGuideSources2,
  peerGuideSources3,
  mainRecordings,
  peerRecordings,
  peerRecordings2,
  peerRecordings3,
  main,
  peer,
  peer2,
  peer3,
] = await Promise.all([
  BackupPilot.frame(0),
  GuideRepairPilot.frame(0),
  PlaylistsPilot.frame(0),
  RemoteEditorPilot.frame(),
  WizardPilot.frame(0),
  SearchPilot.frame(0),
  SearchPilot.frame(1),
  SearchPilot.frame(2),
  SearchPilot.frame(3),
  UpdatesPilot.frame(),
  sportsFrame(0),
  GuideInspectPilot.frame(0),
  GuideInspectPilot.frame(1),
  GuideInspectPilot.frame(2),
  GuideInspectPilot.frame(3),
  GuideSourcesPilot.frame(0),
  GuideSourcesPilot.frame(1),
  GuideSourcesPilot.frame(2),
  GuideSourcesPilot.frame(3),
  RecordingsPilot.frame(0),
  RecordingsPilot.frame(1),
  RecordingsPilot.frame(2),
  RecordingsPilot.frame(3),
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
  const sendSearch = (command: SearchCommand) => SearchPilot.send(command);
  const [search, peerSearch, peerSearch2, peerSearch3] =
    [searchMain, searchPeer, searchPeer2, searchPeer3].map((frame) => searchChrome(frame, sendSearch));
  const guidePickers = guidePickerFrames.map(frame => pickerChrome(frame, true));
  const channelPickers = channelPickerFrames.map(frame => pickerChrome(frame, false));
  return (
    <>
      <Window id="tsx-root-mixed-screens-v1" open={false}>{null}</Window>
      <MixedRoot
        backup={<View testID="tsx-backup" style={{ flex: 1 }}>{() => Backup(backupMain())}</View>}
        customGroups={<View>{() => CustomGroups(customGroups())}</View>}
        guideRepair={<View testID="tsx-guide-repair" style={{ width: "100%" }}>{() => GuideRepair(mainGuideRepair())}</View>}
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
        recordings={<View testID="tsx-recordings">{() => Recordings(mainRecordings())}</View>}
        peerRecordings={<View testID="tsx-peer-recordings">{() => Recordings(peerRecordings())}</View>}
        peerRecordings2={<View testID="tsx-peer-recordings-2">{() => Recordings(peerRecordings2())}</View>}
        peerRecordings3={<View testID="tsx-peer-recordings-3">{() => Recordings(peerRecordings3())}</View>}
        updatesNotes={<View testID="tsx-update-notes" style={{width:"100%"}}>{() => Updates(updatesNotes())}</View>}
        remoteEditor={
          <View testID="tsx-remote-editor-host" style={{ flex: 1 }}>
            {() => RemoteEditor(remoteEditor(), (cmd) => RemoteEditorPilot.send(cmd))}
          </View>
        }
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
