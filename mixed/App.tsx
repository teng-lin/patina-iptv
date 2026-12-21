import { Vpn } from "./Vpn";
import { Recordings } from "./Recordings";
import { Sports, sportsFrame } from "./Sports";
import { Search } from "./Search";
import { mount, nativeModule, Scroll, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { editorFor } from "./TextEditor";

import type { Frame, Item } from "./native";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";
import { SettingsPagesLayout } from "./SettingsPageView";

const { RecordingsPilot, SearchPilot, SettingsPilot, MixedRoot, NativeChannelList } =
  nativeModule<typeof import("./native")>("patina/pilot");
const searchClear = await SearchPilot.frame();
const sportsMain = await sportsFrame(0);
const mainRecordings = await RecordingsPilot.frame(0);
const peerRecordings = await RecordingsPilot.frame(1);
const main = await SettingsPilot.frame(0);
const peer = await SettingsPilot.frame(1);
const label = (s: string) => (
  <Text style={{ color: PATINA_THEME.listText, fontSize: 17 }}>{s}</Text>
);

function Settings(panel: Frame) {
  if (!panel.form) return null;
  if (panel.form.startsWith("vpn-")) return Vpn(panel, SettingsPilot.send);
  const send = (action: number, _id?: string) => {
    SettingsPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
      input: "",
    });
  };
  if (panel.form === "pages") {
    return <SettingsPagesLayout panel={panel} send={send} />;
  }
  const button = ({
    id,
    title,
    active,
    disabled,
    toggle,
    action,
  }: Pick<Item, "id" | "title" | "active" | "action"> & Partial<Item>) => (
    <View
      testID={id}
      accessible
      role={toggle ? "switch" : "button"}
      accessibilityState={toggle ? { checked: active } : { selected: active }}
      accessibilityLabel={title}
      disabled={disabled}
      onPress={() => send(action, id)}
      style={{
        backgroundColor: active ? PATINA_THEME.focusedCell : PATINA_THEME.altBg,
        padding: 10,
        borderRadius: SETTINGS_LAYOUT.rowRadius,
      }}
    >
      <Text
        testID={(active ? "active-" : "plain-") + id}
        style={{
          fontSize: 16,
          color: disabled
            ? PATINA_THEME.disabledText
            : active
              ? PATINA_THEME.focusedText
              : PATINA_THEME.listText,
        }}
      >
        {title}
      </Text>
    </View>
  );
  const actionBtn = (id: string, title: string, act: number) =>
    button({ id, title, action: act, active: false });
  return (
    <View
      testID="settings-content"
      style={{
        flex: 1,
        flexDirection: "row",
        gap: 16,
        padding: 16,
        backgroundColor: PATINA_THEME.panelBg,
      }}
    >
      <Scroll style={{ flex: 1 }} contentStyle={{ gap: 8 }}>
        {label(panel.subject)}
        {label(panel.message)}
        {panel.form === "number" ? (
          <>
            <View style={{ flexDirection: "row", gap: 16, alignItems: "center" }}>
              {actionBtn("minus", "−", panel.minus)}
              {label(panel.amount)}
              {actionBtn("plus", "+", panel.plus)}
            </View>
            {label(panel.range)}
          </>
        ) : null}
        {panel.options.map(button)}
        {["number", "confirm"].includes(panel.form)
          ? actionBtn("save", panel.save, panel.commit)
          : null}
        {actionBtn("cancel", panel.cancel, panel.dismiss)}
      </Scroll>
    </View>
  );
}

// The closed JS window keeps NSH from synthesizing another main window.
// Patina owns the actual main window, secondary windows and native surfaces.
mount(() => (
  <>
    <Window id="tsx-root" open={false}>{null}</Window>
    <MixedRoot
      searchClear={<View style={{width:108,height:48}}>{() => Search(searchClear(), (mount, revision) => SearchPilot.clear(mount, revision))}</View>}
      sports={<View testID="tsx-sports" style={{flex:1}}>{() => Sports(sportsMain())}</View>}
      recordings={<View testID="tsx-recordings">{() => Recordings(mainRecordings())}</View>}
      peerRecordings={<View testID="tsx-peer-recordings">{() => Recordings(peerRecordings())}</View>}
      channels={<NativeChannelList />}
      settings={<View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(main, SettingsPilot, Settings)}</View>}
      peerSettings={<View testID="tsx-peer" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer, SettingsPilot, Settings)}</View>}
    />
  </>
));
