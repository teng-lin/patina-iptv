import { signal, Scroll, Text, View } from "nsh";
import { Input } from "nsh/base";

import type { Command, Frame, Item } from "./native";

const label = (s: string, color = "#E8EDF0") =>
  s ? <Text style={{ color, fontSize: 17 }}>{s}</Text> : null;

export function Vpn(panel: Frame, dispatch: (command: Command) => void) {
  const input = signal(panel.initial);
  const send = (action: number) =>
    dispatch({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
      input: action === panel.commit ? input() : "",
    });
  const button = ({ id, title, active, disabled, action }: Pick<Item, "id" | "title" | "active" | "action"> & Partial<Item>) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityState={{ selected: active }}
      accessibilityLabel={title}
      disabled={disabled}
      onPress={() => send(action)}
      style={{ backgroundColor: active ? "#C8DDEB" : "#1B2631", padding: 8, borderRadius: 6 }}
    >
      <Text
        testID={(active ? "active-" : "plain-") + id}
        style={{ fontSize: 16, color: disabled ? "#8094A8" : active ? "#171C20" : "#E8EDF0" }}
      >
        {title}
      </Text>
    </View>
  );

  if (panel.form === "vpn-blocked") {
    return (
      <View
        testID="vpn-blocked-banner"
        style={{ flex: 1, justifyContent: "flex-end", padding: 20 }}
      >
        <View
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            alignItems: "center",
            gap: 12,
            padding: 14,
            borderRadius: 8,
            backgroundColor: "#1B2631",
          }}
        >
          <View style={{ flex: 1, gap: 4 }}>
            {label(panel.subject, "#F27474")}
            {label(panel.message, "#B8C7D4")}
          </View>
          <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
            {panel.options.map(button)}
          </View>
        </View>
      </View>
    );
  }

  if (panel.form === "vpn-link") {
    return (
      <View
        testID="vpn-link-editor"
        style={{ flex: 1, padding: 16, gap: 8, backgroundColor: "#111820" }}
      >
        <Scroll style={{ flex: 1 }} contentStyle={{ gap: 8 }}>
          {label(panel.subject)}
          {label(panel.range, "#8094A8")}
          {label(panel.message, "#F27474")}
          <Input
            testID="vpn-link-input"
            accessibilityLabel={panel.subject}
            value={input()}
            onChange={({ value }) => input.set(value)}
            onSubmit={() => send(panel.commit)}
            style={{ height: 48, color: "#E8EDF0", backgroundColor: "#1B2631" }}
          />
          {button({ id: "vpn-link-submit", title: panel.save, active: false, action: panel.commit })}
          {button({ id: "vpn-link-cancel", title: panel.cancel, active: false, action: panel.dismiss })}
        </Scroll>
      </View>
    );
  }

  if (panel.form === "vpn-server-picker") {
    return (
      <View
        testID="vpn-server-picker"
        style={{ flex: 1, padding: 16, gap: 8, backgroundColor: "#111820" }}
      >
        {label(panel.subject)}
        {label(panel.message, "#B8C7D4")}
        <Scroll testID="vpn-server-list" style={{ flex: 1 }} contentStyle={{ gap: 4 }}>
          {panel.options.map(button)}
        </Scroll>
        <View style={{ flexDirection: "row", gap: 8 }}>
          {panel.rows.map(button)}
          {button({ id: "vpn-picker-cancel", title: panel.cancel, active: false, action: panel.dismiss })}
        </View>
      </View>
    );
  }

  return null;
}
