import { restoreNews } from "./NewsSetting";
import { mount, signal, Text, View } from "nsh";
import { startGallery } from "./GuideGallery";
import { SettingsPagesLayout } from "./SettingsPageView";
import type { Frame } from "./native";
import { entries } from "./catalog";
import { installScreens, screenSelection } from "./ScreenSlot";
import { presentation } from "./Presentation";
import { api, presentation as bundledTable } from "./BundledDefault";

function hasBundledTable() {
  const current = presentation();
  const roles = Object.keys(bundledTable) as (keyof typeof bundledTable)[];
  return api === 7 && Object.keys(current).length === roles.length &&
    roles.every(role => current[role] === bundledTable[role]);
}

function Fixture() {
  const selection = screenSelection();
  const factor = signal(1);
  const state = signal("waiting");
  // Stands in for the host, which owns whether the list is open.
  const GUIDES = 7;
  const open = signal(false);
  const read = () => ({guides:GUIDES, guidesFocused:false, guidesOpen:open(), guidesKeys:"", surface:0, mount:1, form:"pages", pages:[], rows:[], title:"Settings",
    textFactor:factor(), close:42, hint:"", panelBg:"#222222"}) as unknown as Frame;
  function start(installed: boolean, bundled = false) {
    if (!bundled) void restoreNews();
    void startGallery(async request => {
      if (bundled && request === "index") return {
        entries: entries.map(e => ({...e, installed:true, bundled:true})),
      };
      const id = request.replace(/-[0-9]+$/, "");
      if (id === "index") return {release:installed ? "2.0" : undefined, entries:entries.map(e => ({...e,installed,updateAvailable:installed}))};
      if (id.startsWith("remove-")) return {removed:true};
      return {api:5,id:id.replace("update-", ""),views:{guide:()=>null}};
    }, (value,hooks) => {
      installScreens(value,hooks);
      state.set("installed-"+((value as {id?:string}).id || "builtin"));
      if (bundled && hooks) setTimeout(hooks.failed, 1000);
      hooks?.drawn();
    }).then(()=>state.set("ready"));
  }
  return <View style={{flex:1}}>
    {() => state() === "waiting" ? <View style={{flexDirection:"row"}}>
      <View testID="tv" onPress={()=>start(true,true)}><Text>Bundled guides</Text></View>
      <View testID="installed" onPress={()=>start(true)}><Text>Installed</Text></View>
      <View testID="empty" onPress={()=>start(false)}><Text>Empty</Text></View>
    </View> : null}
    <SettingsPagesLayout read={read} sender={()=>action=>action===GUIDES ? open.set(!open()) : state.set("closed")} />
    <View style={{position:"absolute", left:0,top:0,width:22,height:24}} testID="scale" onPress={()=>factor.set(1.5)}>
      <Text>{state}</Text>
      <Text>{() => (selection() || "host") + (hasBundledTable() ? "-bundled" : "-other")}</Text>
    </View>
  </View>;
}
mount(Fixture);
