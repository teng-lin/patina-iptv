import {type JSX, cleanup, computed, Text, View } from "nsh";
import { Input } from "nsh/base";
import type { Frame, SettingsPilotModule } from "./native";

// One input per open editor. A keystroke publishes a new revision, not a new
// input node. Only callbacks from this still-mounted editor can use it.
export function editorFor(read: () => Frame, api: SettingsPilotModule, render: (panel: Frame) => JSX.Element, pages: (read: () => Frame) => JSX.Element) {
  const editing = computed(() => {
    const p = read();
    return p.form === "text" ? JSON.stringify([p.surface, p.mount, p.subject]) : "";
  });
  // Keep the tab list mounted through new revisions and device changes.
  const pageMount = computed(() => read().form === "pages" ? String(read().mount) : "");
  return () => editing() ? <TextSheet read={read} api={api} />
    : pageMount() ? pages(read) : render(read());
}

function TextSheet(props: {read: () => Frame; api: SettingsPilotModule}) {
  const read = () => props.read();
  let live = true;
  cleanup(() => { live = false; });
  function send(kind: "change" | "commit" | "dismiss", input = "") {
    const p = read();
    if (!live || p.form !== "text") return;
    props.api.send({surface:p.surface, mount:p.mount, version:p.version, action:p[kind], input});
  }
  return <View testID="settings-content" style={{flex:1, padding:24, gap:16, backgroundColor:"#111820"}}>
    <Text style={{color:"#E8EDF0"}}>{read().subject}</Text>
    <Input testID="edit" accessibilityLabel={read().subject} value={read().initial}
           onChange={({value}) => send("change",value)} onSubmit={() => send("commit")}
           style={{height:48,color:"#E8EDF0",backgroundColor:"#1B2631"}} />
    <Text style={{color:"#E8EDF0"}}>{read().message}</Text>
    <View testID="save" accessible role="button" accessibilityLabel={read().save} onPress={() => send("commit")} style={{padding:12}}>
      <Text style={{color:"#E8EDF0"}}>{read().save}</Text>
    </View>
    <View testID="cancel" accessible role="button" accessibilityLabel={read().cancel} onPress={() => send("dismiss")} style={{padding:12}}>
      <Text style={{color:"#E8EDF0"}}>{read().cancel}</Text>
    </View>
  </View>;
}
