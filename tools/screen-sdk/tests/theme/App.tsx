import { mount, signal, Text, View } from "nsh";
import { createTheme, type ThemeOptions } from "./patina-sdk/theme";

const dark = {background:"#000000",text:"#ffffff",muted:"#bbbbbb",accent:"#ffdd00"};
const light = {background:"#ffffff",text:"#000000",muted:"#404040",accent:"#000088"};
let mounts = 0;
function Preview() {
  const palette = signal(dark);
  const options = signal<ThemeOptions>({});
  const theme = createTheme(palette, options);
  const first = theme();
  const serial = ++mounts;
  const {focusRing, playing, selected, live, nowIndicator, ...legacy} = first;
  const marks = {focusRing:"#fff",playing:"#0ff",selected:"#ff0",live:"#f88",nowIndicator:"#afa"};
  const choices: Record<string, ThemeOptions> = {
    extend:{mode:"extend",tokens:{gap:20,motionMs:180}},
    replace:{mode:"replace",tokens:{...first,gap:12}},
    legacy:{mode:"replace",tokens:{...legacy,gap:15}},
    marks:{mode:"extend",tokens:marks},
    custom:{mode:"replace",tokens:{...first,...marks}},
    dim:{mode:"replace",tokens:{...first,focusRing:"#606060"}},
    faint:{mode:"replace",tokens:{...first,playing:first.surface}},
    transparent:{mode:"replace",tokens:{...first,live:"#ffffff00"}},
    partial:{mode:"replace",tokens:{gap:37}},
    unreadable:{mode:"replace",tokens:{...first,text:first.surface,gap:13}},
    alpha:{mode:"replace",tokens:{...first,border:"#ffffffe0",gap:14}},
    nan:{mode:"replace",tokens:{...first,gap:NaN}},
    tiny:{mode:"replace",tokens:{...first,target:32,gap:19}},
    invalid:{mode:"extend",tokens:{accent:"url(bad)",motionMs:Infinity}},
    emphasis:{mode:"extend",tokens:{accent:"#FfA",bodySize:18,target:60}},
    inherit:{mode:"inherit",tokens:{accent:"#eee",target:100}},
    remove:{},
  };
  const step = signal("start");
  const controls: Record<string,()=>void> = {
    light:()=>palette.set(light),
    clone:()=>palette.set({...dark}),
    gray:()=>palette.set({background:"#777",text:"#777",muted:"#777",accent:"#777"}),
    bad:()=>palette.set({background:"",text:"#fff0",muted:"red",accent:"!"}),
    ...Object.fromEntries(Object.entries(choices).map(([name, option])=>[name,()=>options.set(option)])),
  };
  return <View>
    <Text>{()=>[serial,theme().background,theme().accent,theme().onAccent,theme().gap].join("/")}</Text>
    <Text>{()=>JSON.stringify(theme())}</Text>
    <Text>{()=>step()+"-"+(first===theme()?"same":"changed")}</Text>
    {Object.keys(controls).map(name=><View testID={name} onPress={()=>{controls[name]();step.set(name);}}>
      <Text>{name}</Text>
    </View>)}
  </View>;
}
mount(Preview);
