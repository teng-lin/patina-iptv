import { mount, nativeModule, signal, Scroll, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { Input } from "nsh/base";

import type { Frame, Item } from "./native";
const { SettingsPilot, MixedRoot, NativeChannelList } =
  nativeModule<typeof import("./native")>("patina/pilot");
const main = await SettingsPilot.frame(0);
const peer = await SettingsPilot.frame(1);
const label = (s: string) => <Text style={{ color: "#E8EDF0", fontSize: 17 }}>{s}</Text>;

function Settings(panel: Frame) {
  if (!panel.form) return null;
  const input = signal(panel.initial);
  const send = (action: number) =>
    SettingsPilot.send({surface:panel.surface, mount:panel.mount, version:panel.version,
      action, input: action === panel.commit ? input() : ""});
  const button = ({ id, title, active, disabled, toggle, action }: Pick<Item, "id" | "title" | "active" | "action"> & Partial<Item>) => (
    <View testID={id} accessible role={toggle ? "switch" : id.startsWith("page-") ? "tab" : "button"} accessibilityState={toggle ? { checked: active } : {selected: active}} accessibilityLabel={title} disabled={disabled}
      onPress={() => send(action)}
      style={{ backgroundColor: active ? "#C8DDEB" : "#1B2631", padding: 8, borderRadius: 6 }}>
      <Text testID={(active ? "active-" : "plain-") + id}
        style={{ fontSize: 16, color: disabled ? "#8094A8" : active ? "#171C20" : "#E8EDF0" }}>
        {title}
      </Text>
    </View>
  );
  const action = (id: string, title: string, action: number) => button({ id, title, action, active: false });
  const mapping = panel.rows.some(r => r.id.startsWith("mapping-"));
  const entry = panel.form === "text";
  return (
    <View testID="settings-content" style={{ flex: 1, flexDirection: "row", gap: 16, padding: 16, backgroundColor: "#111820" }}>
      {panel.form === "pages" ? <>
        <View style={{ width: 200, gap: 4 }}>{action("close","Close",panel.close)}{panel.pages.map(button)}</View>
        <Scroll testID={mapping ? "mapping-list" : "row-list"} style={{ flex: 1 }} contentStyle={{gap: 4}}>
          {panel.rows.map(r => r.playlist ? (
            <View style={{flexDirection:"row",gap:6}}>
              {button(r)}{action("more-" + r.id,"…",r.more)}{action("delete-" + r.id,"Delete",r.delete)}
            </View>
          ) : button(r))}
          {label(panel.message)}
        </Scroll>
      </> : <Scroll style={{flex: 1}} contentStyle={{gap: 8}}>
        {label(panel.subject)}
        {label(panel.message)}
        {entry ? <Input testID="edit" accessibilityLabel={panel.subject}
          value={input()} onChange={({value}) => input.set(value)} onSubmit={() => send(panel.commit)}
          style={{height:48,color:"#E8EDF0",backgroundColor:"#1B2631"}} /> : null}
        {panel.form === "number" ? <>
          <View style={{ flexDirection: "row", gap: 16, alignItems: "center" }}>
            {action("minus", "−",panel.minus)}{label(panel.amount)}{action("plus", "+",panel.plus)}
          </View>
          {label(panel.range)}
        </> : null}
        {panel.options.map(button)}
        {entry || ["number","confirm"].includes(panel.form) ? action("save",panel.save,panel.commit) : null}
        {action("cancel",panel.cancel,panel.dismiss)}
      </Scroll>}
    </View>
  );
}

// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
mount(() => <>
  <Window id="tsx-root" open={false}>{null}</Window>
  <MixedRoot channels={<NativeChannelList />}
             settings={<View testID="tsx-settings" style={{flex:1}}>{() => Settings(main())}</View>}
             peerSettings={<View testID="tsx-peer" style={{flex:1}}>{() => Settings(peer())}</View>}
  />
</>);
