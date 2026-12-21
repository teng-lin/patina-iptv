import { Vpn } from "./Vpn";
import { Recordings } from "./Recordings";
import { Sports, sportsFrame } from "./Sports";
import { Search } from "./Search";
import { mount, nativeModule, Scroll, Text, View } from "nsh";
import { Window } from "nsh/desktop";
import { editorFor } from "./TextEditor";

import type { Frame, Item, MixedRootProps } from "./native";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";
import { SettingsPagesLayout, revealAfterLayout } from "./SettingsPageView";

const { RecordingsPilot, SearchPilot, SettingsPilot, MixedRoot: RootHost, NativeGuideGrid, NativeChannelList } =
  nativeModule<typeof import("./native")>("patina/pilot");
// The NSH registry also serves Rust control fixtures with optional slots.
// Every Settings slot in the desktop bundle is mandatory.
type SettingsSlots = Extract<keyof MixedRootProps, "settings" | `peerSettings${string}`>;
type DesktopProps = MixedRootProps & {
  [K in SettingsSlots]: import("nsh").JSX.Element;
};
const MixedRoot: (props: DesktopProps) => ReturnType<typeof RootHost> = RootHost;

const searchClear = await SearchPilot.frame();
const sportsMain = await sportsFrame(0);
const mainRecordings = await RecordingsPilot.frame(0);
const peerRecordings = await RecordingsPilot.frame(1);
const main = await SettingsPilot.frame(0);
const peer = await SettingsPilot.frame(1);
function sender(panel: Frame) {
  return (action: number, _id?: string) => {
    SettingsPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
      input: "",
    });
  };
}

function Pages(read: () => Frame) {
  return <SettingsPagesLayout read={read} sender={sender} />;
}

function Settings(panel: Frame) {
  const label = (s: string) => (
    <Text style={{ color: PATINA_THEME.listText, fontSize: 17 * panel.textFactor }}>{s}</Text>
  );
  if (!panel.form) return null;
  if (panel.form.startsWith("vpn-")) return Vpn(panel, SettingsPilot.send);
  const send = sender(panel);
  const option = (item: Item) => {
    const reveal = revealAfterLayout(item.focused ? "center" : undefined);
    return (
      <View
        testID={item.id}
        ref={reveal.ref}
        onLayout={reveal.onLayout}
        accessible
        role="option"
        accessibilityState={{ selected: item.active, disabled: item.disabled }}
        accessibilityLabel={item.title}
        disabled={item.disabled}
        onPress={() => send(item.action, item.id)}
        style={{
          backgroundColor: item.focused ? PATINA_THEME.focusedCell : panel.altBg,
          flexDirection: "row",
          alignItems: "center",
          gap: 12,
          padding: 10,
          borderRadius: SETTINGS_LAYOUT.rowRadius,
        }}
      >
        <View testID={(item.focused ? "focused-" : "resting-") + item.id} style={{ flex: 1 }}>
          <Text
            testID={(item.active ? "active-" : "plain-") + item.id}
            style={{ fontSize: 16 * panel.textFactor, color: item.focused ? PATINA_THEME.focusedText : PATINA_THEME.listText }}
          >
            {(item.active ? "✓  " : "    ") + item.title}
          </Text>
        </View>
        {item.swatch ? (
          <View
            testID={"swatch-" + item.id}
            style={{ width: SETTINGS_LAYOUT.swatchSize, height: SETTINGS_LAYOUT.swatchSize,
              backgroundColor: item.swatch, borderRadius: 3 }}
          />
        ) : null}
      </View>
    );
  };
  const actionBtn = (id: string, title: string, action: number) => (
    <View testID={id} accessible role="button" accessibilityLabel={title}
      onPress={() => send(action, id)}
      style={{ backgroundColor: panel.altBg, padding: 10, borderRadius: SETTINGS_LAYOUT.rowRadius }}>
      {label(title)}
    </View>
  );
  return (
    <View
      testID="settings-editor"
      style={{ flex: 1, flexDirection: "row" }}
    >
      <View
        testID="editor-backdrop"
        style={{ flex: 1, backgroundColor: PATINA_THEME.scrim }}
        onPress={() => send(panel.dismiss)}
      />
      <View
        style={{
          width: panel.form === "choice" ? 400 : 480,
          maxWidth: "92%",
          padding: 16,
          backgroundColor: panel.panelBg,
        }}
      >
        <Scroll style={{ flex: 1 }} contentStyle={{ gap: 8 }}>
          {label(panel.subject)}
          {label(panel.message)}
          {panel.form === "number" ? (
            <>
              <View style={{ flexDirection: "row", gap: 16, alignItems: "center" }}>
                {actionBtn("minus", "−", panel.minus)}
                {label("◀  " + panel.amount + "  ▶")}
                {actionBtn("plus", "+", panel.plus)}
              </View>
              {label(panel.range)}
            </>
          ) : null}
          {panel.options.map(option)}
          {["number", "confirm"].includes(panel.form)
            ? actionBtn("save", panel.save, panel.commit)
            : null}
          {actionBtn("cancel", panel.cancel, panel.dismiss)}
        </Scroll>
      </View>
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
      guide={<NativeGuideGrid />}
      channels={<NativeChannelList />}
      settings={<View testID="tsx-settings" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(main, SettingsPilot, Settings, Pages)}</View>}
      peerSettings={<View testID="tsx-peer" style={{ flex: 1, pointerEvents: "box-none" }}>{editorFor(peer, SettingsPilot, Settings, Pages)}</View>}
    />
  </>
));
