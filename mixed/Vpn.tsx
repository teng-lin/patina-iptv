import { cleanup, signal, Scroll, Text, View } from "nsh";
import { Input } from "nsh/base";

import type { Command, Frame, Item, SettingsBridgeModule } from "./native";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";
import { revealAfterLayout } from "./SettingsPageView";

// Mounted editor-local state for vpn-link (mirrors TextSheet). Preserves the
// Input node and local draft across same-editor revisions (e.g. validation
// errors or busy state) without module-level state, and drops the draft on
// unmount (Back, cancel, close window, or navigating away).
export function VpnLinkSheet(props: { read: () => Frame; api: SettingsBridgeModule }) {
  const read = () => props.read();
  const opened = read();
  const input = signal(opened.initial);
  let live = true;
  cleanup(() => {
    live = false;
  });

  function matches(p: Frame) {
    return (
      live &&
      p.form === "vpn-link" &&
      p.surface === opened.surface &&
      p.mount === opened.mount &&
      p.subject === opened.subject
    );
  }

  function send(kind: "commit" | "dismiss", submit = false) {
    const p = read();
    if (!matches(p)) return;
    const action = p[kind];
    if (!action) return;
    (submit ? props.api.submit : props.api.send)({
      surface: p.surface,
      mount: p.mount,
      version: p.version,
      action,
      input: kind === "commit" ? input() : "",
    });
  }

  function onChange(value: string) {
    if (!matches(read())) return;
    input.set(value);
  }

  return (
    <View testID="vpn-link-editor" style={{ flex: 1, flexDirection: "row" }}>
      <View
        testID="vpn-link-backdrop"
        style={{ flex: 1, backgroundColor: PATINA_THEME.scrim }}
        onPress={() => send("dismiss")}
      />
      <View
        style={{
          width: 480,
          maxWidth: "92%",
          padding: 16,
          gap: 8,
          backgroundColor: read().panelBg || "#111820",
        }}
      >
        <Scroll style={{ flex: 1 }} contentStyle={{ gap: 8 }}>
          {() => {
            const p = read();
            const scale = p.textFactor || 1;
            const busy = p.commit === 0;
            return (
              <>
                {p.subject ? (
                  <Text style={{ color: PATINA_THEME.listText, fontSize: 17 * scale }}>
                    {p.subject}
                  </Text>
                ) : null}
                {p.range ? (
                  <Text style={{ color: PATINA_THEME.secondaryText, fontSize: 17 * scale }}>
                    {p.range}
                  </Text>
                ) : null}
                {p.message ? (
                  <Text
                    testID={busy ? "vpn-link-busy" : "vpn-link-error"}
                    style={{
                      color: busy ? PATINA_THEME.secondaryText : PATINA_THEME.error,
                      fontSize: 17 * scale,
                    }}
                  >
                    {p.message}
                  </Text>
                ) : null}
              </>
            );
          }}
          <Input
            testID="vpn-link-input"
            accessibilityLabel={read().subject}
            value={input()}
            onChange={({ value }) => onChange(value)}
            onSubmit={() => send("commit", true)}
            style={{
              height: 48,
              color: PATINA_THEME.listText,
              backgroundColor: read().altBg || "#1B2631",
            }}
          />
          {() => {
            const p = read();
            const scale = p.textFactor || 1;
            const altBg = p.altBg || "#1B2631";
            const busy = p.commit === 0;
            return (
              <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: 8 }}>
                <View
                  testID="vpn-link-cancel"
                  accessible
                  role="button"
                  accessibilityLabel={p.cancel}
                  onPress={() => send("dismiss")}
                  style={{
                    backgroundColor: altBg,
                    padding: 10,
                    borderRadius: SETTINGS_LAYOUT.rowRadius,
                  }}
                >
                  <Text style={{ fontSize: 16 * scale, color: PATINA_THEME.listText }}>
                    {p.cancel}
                  </Text>
                </View>
                <View
                  testID="vpn-link-submit"
                  accessible
                  role="button"
                  accessibilityState={{ disabled: busy }}
                  accessibilityLabel={p.save}
                  disabled={busy}
                  onPress={() => send("commit")}
                  style={{
                    backgroundColor: altBg,
                    padding: 10,
                    borderRadius: SETTINGS_LAYOUT.rowRadius,
                  }}
                >
                  <Text
                    style={{
                      fontSize: 16 * scale,
                      color: busy ? PATINA_THEME.disabledText : PATINA_THEME.listText,
                    }}
                  >
                    {p.save}
                  </Text>
                </View>
              </View>
            );
          }}
        </Scroll>
      </View>
    </View>
  );
}

export function Vpn(panel: Frame, dispatch: (command: Command) => void) {
  const scale = panel.textFactor || 1;
  const altBg = panel.altBg || "#1B2631";
  const accentLight = panel.accentLight || PATINA_THEME.focusedCell;

  const label = (s: string, color: string = PATINA_THEME.listText, testID?: string) =>
    s ? <Text testID={testID} style={{ color, fontSize: 17 * scale }}>{s}</Text> : null;

  const send = (action: number) => {
    if (!action) return;
    dispatch({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
      input: "",
    });
  };

  const button = ({
    id,
    title,
    label: spoken,
    active,
    focused,
    disabled,
    action,
  }: Pick<Item, "id" | "title" | "active" | "action"> & Partial<Item>) => {
    const highlighted = Boolean(focused ?? active);
    const isDisabled = Boolean(disabled) || !action;
    return (
      <View
        testID={id}
        accessible
        role="button"
        accessibilityState={{ selected: highlighted, disabled: isDisabled }}
        accessibilityLabel={spoken || title}
        disabled={isDisabled}
        onPress={() => send(action)}
        style={{
          backgroundColor: highlighted ? PATINA_THEME.focusedCell : altBg,
          padding: 10,
          borderRadius: SETTINGS_LAYOUT.rowRadius,
        }}
      >
        <Text
          testID={(highlighted ? "active-" : "plain-") + id}
          style={{
            fontSize: 16 * scale,
            color: isDisabled
              ? PATINA_THEME.disabledText
              : highlighted
                ? PATINA_THEME.focusedText
                : PATINA_THEME.listText,
          }}
        >
          {title}
        </Text>
      </View>
    );
  };

  if (panel.form === "vpn-blocked") {
    return (
      <View
        testID="vpn-blocked-banner"
        style={{
          flex: 1,
          justifyContent: "flex-end",
          alignItems: "center",
          padding: 20,
          pointerEvents: "box-none",
        }}
      >
        <View
          style={{
            width: SETTINGS_LAYOUT.panelWidth,
            maxWidth: "96%",
            flexDirection: "row",
            flexWrap: "wrap",
            alignItems: "center",
            gap: 12,
            padding: 14,
            borderRadius: SETTINGS_LAYOUT.rowRadius,
            borderWidth: 1.5,
            borderColor: PATINA_THEME.error,
            backgroundColor: altBg,
            pointerEvents: "auto",
          }}
        >
          <View style={{ flex: 1, minWidth: 220, gap: 4 }}>
            {label(panel.subject, PATINA_THEME.error)}
            {label(panel.message, PATINA_THEME.secondaryText)}
          </View>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
            {panel.options.map(button)}
          </View>
        </View>
      </View>
    );
  }

  if (panel.form === "vpn-server-picker") {
    const serverOption = (item: Item) => {
      const reveal = revealAfterLayout(item.focused ? "center" : undefined);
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
          accessibilityLabel={item.label || item.title}
          disabled={item.disabled}
          onPress={() => send(item.action)}
          style={{
            backgroundColor: item.focused ? PATINA_THEME.focusedCell : altBg,
            padding: 10,
            borderRadius: SETTINGS_LAYOUT.rowRadius,
          }}
        >
          <Text
            testID={(item.active ? "active-" : "plain-") + item.id}
            style={{
              fontSize: 16 * scale,
              color: item.focused
                ? PATINA_THEME.focusedText
                : item.active
                  ? accentLight
                  : PATINA_THEME.listText,
            }}
          >
            {(item.active ? "✓  " : "    ") + item.title}
          </Text>
        </View>
      );
    };

    return (
      <View testID="vpn-server-picker" style={{ flex: 1, flexDirection: "row" }}>
        <View
          testID="vpn-picker-backdrop"
          style={{ flex: 1, backgroundColor: PATINA_THEME.scrim }}
          onPress={() => send(panel.dismiss)}
        />
        <View
          style={{
            width: 520,
            maxWidth: "92%",
            padding: 16,
            gap: 8,
            backgroundColor: altBg,
          }}
        >
          {label(panel.subject)}
          {label(panel.message, PATINA_THEME.secondaryText)}
          <Scroll testID="vpn-server-list" style={{ flex: 1 }} contentStyle={{ gap: 4 }}>
            {panel.options.map(serverOption)}
          </Scroll>
          <View style={{ flexDirection: "row", flexWrap: "wrap", justifyContent: "flex-end", gap: 8 }}>
            {panel.rows.map(button)}
          </View>
        </View>
      </View>
    );
  }

  return null;
}
