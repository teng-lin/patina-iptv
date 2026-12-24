import { rail } from "./desktop";
import { mount, signal, Text, View } from "nsh";
import type { DestinationFrame } from "../../DestinationSDK";
import type { CatalogFrame, GuideHeaderFrame } from "../../native";
import { DesktopRail } from "../../Rail";
import { fullView, installScreens, screenSelection } from "../../ScreenSlot";

const surface = 0;
const catalog = signal({surface, mount: 3, version: 1, visible: true,
  group:"", groups:[{ label:"Local news",action:7 }], rows:[], previous:0, next:0, back:0} as CatalogFrame);
let saved: (() => void) | undefined;
const action = (id: string, run: () => void) =>
  <View testID={id} onPress={run} style={{height:36}}><Text>{id}</Text></View>;
function render({ channels }: DestinationFrame) {
  const group = channels?.groups[0];
  if (group) saved = group.open;
  return <View>
    <Text>{group?.label || "Unavailable"}</Text>
    {action("foreign", () => catalog.set({...catalog(), surface: 1}))}
    {action("remove", () => install(false, hasGuide))}
    {action("close", () => rail.set({...rail(), destination:0}))}
  </View>;
}
let hasGuide = false;
function install(news: boolean, custom = false) {
  hasGuide = custom;
  installScreens({ api: 5, views: custom ? { guide: () => <Text>Custom guide</Text> } : {},
    channelDestinations: news ? {news: {id:"news",title:"News",source:"channels",items:[],render}} : {} });
}
install(true);
mount(() => {
  const selection = screenSelection();
  return <View style={{flex:1}}>
    <View style={{height:220}}><DesktopRail frame={rail} selection={selection}
      guide={() => ({ surface } as GuideHeaderFrame)}
      sources={{ channels: catalog, media: () => {throw Error("Unexpected media access");} }} /></View>
    <Text>{selection}</Text>
    {() => fullView("guide", draw => draw({} as Parameters<typeof draw>[0])) ?? <Text>Built-in guide</Text>}
    {action("custom", () => install(true, true))}
    {action("peer", () => rail.set({...rail(), surface: rail().surface ? 0 : 1}))}
    {action("replay", () => saved?.())}
  </View>;
});
