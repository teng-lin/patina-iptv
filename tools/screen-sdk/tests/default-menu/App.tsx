import { mount, signal, Text, View } from "nsh";
import { DefaultMenu, DefaultDescription } from "patina-sdk";

function Example() {
  const log = signal("_");
  const emit = (value: string) => () => log.set(log() + value);
  const row = {
    title:"North", subtitle:"Local", focused:true, enabled:true, wraps:true,
    isHeading:false, info:false, hasCheckbox:true, checked:true,
    well:"1", evidence:"Listed", tentative:true,
  };
  const menu = {
    scale:1, titleTextSize:18, sectionTextSize:16, itemTextSize:15, captionTextSize:13,
    accent:"#336699", altBg:"#223344", league:"League", gameState:"Live", score:"",
    backLabel:"Back", onBack:emit("B"),
  };
  const card = {
    scale:1, title:"Feature", subtitle:"Evening", body:"Synopsis", panelBg:"#223344",
    titleTextSize:18, subtitleTextSize:14, bodyTextSize:14, buttonTextSize:16, recordLabel:"Record",
  };
  return <View style={{flex:1}}>
    <Text>{log()}</Text>
    {DefaultMenu({...menu, game:false, fixedHeading:"Options", rows:[
      {...row, onPress:emit("P"), onContext:emit("C")},
      {...row, title:"Unavailable", subtitle:"", focused:false, enabled:false, hasCheckbox:false},
    ]})}
    {DefaultMenu({...menu, game:true, fixedHeading:"Match", rows:[
      {...row, title:"South", onPress:emit("S")},
    ]})}
    {DefaultDescription({...card, onRecord:emit("R")})}
    {DefaultDescription({...card, title:"Replay", recordLabel:"Hidden"})}
  </View>;
}
mount(Example);
