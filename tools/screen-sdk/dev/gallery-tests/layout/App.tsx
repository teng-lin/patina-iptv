import { mount, signal, Text, View } from "nsh";
import { startGallery } from "./GuideGallery";
import { SettingsPagesLayout } from "./SettingsPageView";
import type { Frame } from "./native";
import { entries } from "./catalog";

function Fixture() {
  const factor = signal(1);
  const state = signal("waiting");
  const read = () => ({surface:0, mount:1, form:"pages", pages:[], rows:[], title:"Settings",
    textFactor:factor(), close:42, hint:"", panelBg:"#222222"}) as unknown as Frame;
  void startGallery(async id => id==="index" ? {entries} : {api:5,id}, (value,hooks) => {
    state.set("installed-"+((value as {id?:string}).id || "builtin"));
    hooks?.drawn();
  }).then(()=>state.set("ready"));
  return <View style={{flex:1}}>
    <SettingsPagesLayout read={read} sender={()=>()=>state.set("closed")} />
    <View style={{position:"absolute", left:0,top:0,width:22,height:24}} testID="scale" onPress={()=>factor.set(1.5)}>
      <Text>{state}</Text>
    </View>
  </View>;
}
mount(Fixture);
