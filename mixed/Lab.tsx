// Experimental screens are exercised separately from the desktop Settings build.
import { nativeModule } from "nsh";
import { Recordings } from "./Recordings";
import { Sports, sportsFrame } from "./Sports";
import { SearchControls, SearchStatus } from "./Search";
import { Updates } from "./Updates";
import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { editorFor } from "./TextEditor";
import { MixedRoot, SettingsBridge, Settings, Pages } from "./Settings";

const { RecordingsPilot, SearchPilot, UpdatesPilot, NativeGuideGrid, NativeChannelList } =
  nativeModule<typeof import("./native")>("patina/desktop");
const [
  searchHeader,
  updatesNotes,
  sportsMain,
  mainRecordings,
  peerRecordings,
  peerRecordings2,
  peerRecordings3,
  main,
  peer,
  peer2,
  peer3,
] = await Promise.all([
  SearchPilot.frame(),
  UpdatesPilot.frame(),
  sportsFrame(0),
  RecordingsPilot.frame(0),
  RecordingsPilot.frame(1),
  RecordingsPilot.frame(2),
  RecordingsPilot.frame(3),
  SettingsBridge.frame(0),
  SettingsBridge.frame(1),
  SettingsBridge.frame(2),
  SettingsBridge.frame(3),
]);
// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
// The closed window ID identifies the desktop bundle when Cargo stages it.
mount(() => (
  <>
    <Window id="tsx-root-mixed-screens-v1" open={false}>{null}</Window>
    <MixedRoot
      searchControls={<View>{() => SearchControls(searchHeader(),
        (mount, revision) => SearchPilot.clear(mount, revision),
        (mount, revision) => SearchPilot.close(mount, revision),
      )}</View>}
      searchStatus={<View>{() => SearchStatus(searchHeader())}</View>}
      sports={<View testID="tsx-sports" style={{flex:1}}>{() => Sports(sportsMain())}</View>}
      recordings={<View testID="tsx-recordings">{() => Recordings(mainRecordings())}</View>}
      peerRecordings={<View testID="tsx-peer-recordings">{() => Recordings(peerRecordings())}</View>}
      peerRecordings2={<View testID="tsx-peer-recordings-2">{() => Recordings(peerRecordings2())}</View>}
      peerRecordings3={<View testID="tsx-peer-recordings-3">{() => Recordings(peerRecordings3())}</View>}
      updatesNotes={<View testID="tsx-update-notes" style={{width:"100%"}}>{() => Updates(updatesNotes())}</View>}
      guide={<NativeGuideGrid />}
      channels={<NativeChannelList />}
      settings={<View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(main, SettingsBridge, Settings, Pages)}</View>}
      peerSettings={<View testID="tsx-peer" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer, SettingsBridge, Settings, Pages)}</View>}
      peerSettings2={<View testID="tsx-peer-2" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer2, SettingsBridge, Settings, Pages)}</View>}
      peerSettings3={<View testID="tsx-peer-3" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer3, SettingsBridge, Settings, Pages)}</View>}
    />
  </>
));
