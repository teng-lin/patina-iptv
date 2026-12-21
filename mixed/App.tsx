import { type JSX, mount, nativeModule, signal, Scroll, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { Input } from "nsh/base";

type Item = { id: string; title: string; active: boolean; disabled?: boolean; playlist?: boolean; toggle?: boolean };
type Frame = {
  version: number; mount: number;
  pages: Item[]; rows: Item[]; options: Item[];
  subject: string; amount: string; range: string; save: string; cancel: string;
  initial: string; message: string;
  form: "" | "pages" | "text" | "number" | "choice" | "confirm";
};
type Bridge = {
  frame(): Promise<() => Frame>;
  send(mount: number, version: number, command: string, input: string): void;
};
const { SettingsPilot, MixedRoot, NativeChannelList } = nativeModule<{
  SettingsPilot: Bridge;
  MixedRoot: (p: {channels: JSX.Element; settings: JSX.Element}) => JSX.Element;
  NativeChannelList: () => JSX.Element;
}>("patina/pilot");

const frame = await SettingsPilot.frame();
const label = (s: string) => <Text style={{ color: "#E8EDF0", fontSize: 17 }}>{s}</Text>;

function Settings() {
  const panel = frame();
  if (!panel.form) return null;
  const input = signal(panel.initial);
  const send = (id: string) =>
    SettingsPilot.send(panel.mount, panel.version, id, id === "save" ? input() : "");
  const button = ({ id, title, active, disabled, toggle }: Item) => (
    <View testID={id} accessible role={toggle ? "switch" : id.startsWith("page-") ? "tab" : "button"} accessibilityState={toggle ? { checked: active } : {selected: active}} accessibilityLabel={title} disabled={disabled}
      onPress={() => send(id)}
      style={{ backgroundColor: active ? "#C8DDEB" : "#1B2631", padding: 8, borderRadius: 6 }}>
      <Text testID={(active ? "active-" : "plain-") + id}
        style={{ fontSize: 16, color: disabled ? "#8094A8" : active ? "#171C20" : "#E8EDF0" }}>
        {title}
      </Text>
    </View>
  );
  const action = (id: string, title: string) => button({ id, title, active: false });
  const mapping = panel.rows.some(r => r.id.startsWith("mapping-"));
  const entry = panel.form === "text";
  return (
    <View testID="settings-content" style={{ flex: 1, flexDirection: "row", gap: 16, padding: 16, backgroundColor: "#111820" }}>
      {panel.form === "pages" ? <>
        <View style={{ width: 200, gap: 4 }}>{action("close","Close")}{panel.pages.map(button)}</View>
        <Scroll testID={mapping ? "mapping-list" : "row-list"} style={{ flex: 1 }} contentStyle={{gap: 4}}>
          {panel.rows.map(r => r.playlist ? (
            <View style={{flexDirection:"row",gap:6}}>
              {button(r)}{action("more-" + r.id,"…")}{action("delete-" + r.id,"Delete")}
            </View>
          ) : button(r))}
          {label(panel.message)}
        </Scroll>
      </> : <Scroll style={{flex: 1}} contentStyle={{gap: 8}}>
        {label(panel.subject)}
        {label(panel.message)}
        {entry ? <Input testID="edit" accessibilityLabel={panel.subject}
          value={input()} onChange={({value}) => input.set(value)} onSubmit={() => send("save")}
          style={{height:48,color:"#E8EDF0",backgroundColor:"#1B2631"}} /> : null}
        {panel.form === "number" ? <>
          <View style={{ flexDirection: "row", gap: 16, alignItems: "center" }}>
            {action("minus", "−")}{label(panel.amount)}{action("plus", "+")}
          </View>
          {label(panel.range)}
        </> : null}
        {panel.options.map(button)}
        {entry || ["number","confirm"].includes(panel.form) ? action("save",panel.save) : null}
        {action("cancel",panel.cancel)}
      </Scroll>}
    </View>
  );
}

// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
mount(() => <>
  <Window id="tsx-root" open={false}>{null}</Window>
  <MixedRoot channels={<NativeChannelList />}
             settings={<View testID="tsx-settings" style={{flex:1}}>{() => Settings()}</View>} />
</>);
