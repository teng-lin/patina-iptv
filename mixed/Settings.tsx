import { nativeModule, Scroll, Text, View } from "nsh";
import type { Frame, Item, MixedRootProps, SettingsSurface } from "./native";
import { editorFor } from "./TextEditor";
import { Vpn } from "./Vpn";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";
import { SettingsPagesLayout, revealAfterLayout } from "./SettingsPageView";

export const { SettingsBridge, MixedRoot: RootHost } =
  nativeModule<typeof import("./native")>("patina/desktop");
// The NSH registry also serves Rust control fixtures with optional slots.
// The typed Settings renderer in the desktop bundle is mandatory.
type DesktopProps = MixedRootProps & {
  renderSettings: NonNullable<MixedRootProps["renderSettings"]>;
};
export const MixedRoot: (props: DesktopProps) => ReturnType<typeof RootHost> = RootHost;

export function settingsRenderer(frames: readonly (() => Frame)[]) {
  return ({ surface }: SettingsSurface) => {
    const read = frames[surface];
    if (!read) return null;
    const testID =
      surface === 0 ? "tsx-settings" : surface === 1 ? "tsx-peer" : `tsx-peer-${surface}`;
    return (
      <View testID={testID} style={{ flex: 1, pointerEvents: "box-none" }}>
        {editorFor(read, SettingsBridge, Settings, Pages)}
      </View>
    );
  };
}

function sender(panel: Frame) {
  return (action: number, _id?: string) => {
    SettingsBridge.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
      input: "",
    });
  };
}

export function Pages(read: () => Frame) {
  return <SettingsPagesLayout read={read} sender={sender} />;
}

export function Settings(panel: Frame) {
  if (!panel.form) return null;
  if (panel.form.startsWith("vpn-")) return Vpn(panel, SettingsBridge.send);
  const send = sender(panel);
  const scale = panel.textFactor || 1;
  const heading =
    panel.form === "confirm" && panel.subject && !panel.subject.endsWith("?")
      ? panel.subject + "?"
      : panel.subject;
  const isChoice = panel.form === "choice";
  const option = (item: Item) => {
    const reveal = revealAfterLayout(item.focused ? "center" : undefined);
    const fg = item.focused ? PATINA_THEME.focusedText : PATINA_THEME.listText;
    return (
      <View
        testID={item.id}
        ref={reveal.ref}
        onLayout={reveal.onLayout}
        accessible
        role="option"
        accessibilityState={{
          selected: item.active,
          checked: item.active,
          disabled: item.disabled,
        }}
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
            style={{ fontSize: 16 * scale, color: fg }}
          >
            {(item.active ? "✓  " : "    ") + item.title}
          </Text>
        </View>
        {item.swatch ? (
          <View
            testID={"swatch-" + item.id}
            style={{
              width: SETTINGS_LAYOUT.swatchSize,
              height: SETTINGS_LAYOUT.swatchSize,
              backgroundColor: item.swatch,
              borderWidth: 1,
              borderColor: fg,
              borderRadius: 3,
            }}
          />
        ) : null}
      </View>
    );
  };
  const actionBtn = (id: string, title: string, action: number, primary = false, minWidth?: number) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={title}
      onPress={() => send(action, id)}
      style={{
        minWidth,
        alignItems: "center",
        justifyContent: "center",
        backgroundColor: primary ? PATINA_THEME.focusedCell : PATINA_THEME.restingBg,
        paddingHorizontal: 16,
        paddingVertical: 10,
        borderRadius: SETTINGS_LAYOUT.rowRadius,
      }}
    >
      <Text
        style={{
          color: primary ? PATINA_THEME.focusedText : PATINA_THEME.listText,
          fontSize: 16 * scale,
        }}
      >
        {title}
      </Text>
    </View>
  );
  const backdrop = (
    <View
      testID="editor-backdrop"
      style={
        isChoice
          ? { flex: 1, backgroundColor: PATINA_THEME.scrim }
          : {
              position: "absolute",
              top: 0,
              right: 0,
              bottom: 0,
              left: 0,
              backgroundColor: PATINA_THEME.scrim,
            }
      }
      onPress={() => send(panel.dismiss)}
    />
  );
  const body = (
    <>
      <Text
        style={{
          color: PATINA_THEME.brightText,
          fontSize: 20 * scale,
          fontWeight: "600",
        }}
      >
        {heading}
      </Text>
      {panel.message ? (
        <Text
          style={{
            color:
              panel.form === "confirm"
                ? PATINA_THEME.listText
                : PATINA_THEME.secondaryText,
            fontSize: (panel.form === "confirm" ? 16 : 14) * scale,
          }}
        >
          {panel.message}
        </Text>
      ) : null}
      {panel.form === "number" ? (
        <>
          <View
            style={{
              flexDirection: "row",
              gap: 20,
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            {actionBtn("minus", "−", panel.minus, false, 56)}
            <Text
              style={{
                color: panel.accentLight || PATINA_THEME.brightText,
                fontSize: 20 * scale,
                fontWeight: "600",
              }}
            >
              {"◀  " + panel.amount + "  ▶"}
            </Text>
            {actionBtn("plus", "+", panel.plus, false, 56)}
          </View>
          {panel.range ? (
            <Text style={{ color: PATINA_THEME.secondaryText, fontSize: 14 * scale }}>
              {panel.range}
            </Text>
          ) : null}
        </>
      ) : null}
      {panel.options.map(option)}
      {isChoice ? (
        actionBtn("cancel", panel.cancel, panel.dismiss)
      ) : (
        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: 12 }}>
          {actionBtn("cancel", panel.cancel, panel.dismiss)}
          {["number", "confirm"].includes(panel.form)
            ? actionBtn("save", panel.save, panel.commit, panel.form === "confirm")
            : null}
        </View>
      )}
    </>
  );
  if (isChoice) {
    return (
      <View testID="settings-editor" style={{ flex: 1, flexDirection: "row" }}>
        {backdrop}
        <View
          style={{
            width: 400,
            maxWidth: "92%",
            padding: 16,
            backgroundColor: panel.panelBg,
          }}
        >
          <Scroll style={{ flex: 1 }} contentStyle={{ gap: 8 }}>
            {body}
          </Scroll>
        </View>
      </View>
    );
  }
  return (
    <View
      testID="settings-editor"
      style={{
        flex: 1,
        alignItems: "center",
        justifyContent: "center",
        padding: 16,
      }}
    >
      {backdrop}
      <View
        style={{
          width: 480,
          maxWidth: "92%",
          padding: 20,
          gap: 14,
          borderRadius: SETTINGS_LAYOUT.rowRadius,
          backgroundColor: panel.panelBg,
        }}
      >
        {body}
      </View>
    </View>
  );
}
