import { nativeModule, Scroll, Text, View } from "nsh";

import type { SportsFrame, SportsItem } from "./native";

const { SportsPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export function sportsChrome(panel: SportsFrame) {
  return (
    <View testID="tsx-sports" style={{ flex: 1 }}>
      {Sports(panel)}
    </View>
  );
}

export function Sports(panel: SportsFrame) {
  if (!panel.visible) return null;
  const send = (action: number) =>
    SportsPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
    });

  const controlButton = (c: SportsItem, group: boolean) => {
    const options = group ? () => send(c.detailsAction) : undefined;
    return (
      <View
        testID={c.id}
        accessible
        focusable
        role={group ? "tab" : c.isSwitch ? "switch" : "button"}
        accessibilityState={
          c.isSwitch ? { checked: c.checked } : { selected: c.active }
        }
        accessibilityLabel={c.title}
        onPress={() => send(c.action)}
        onLongPress={options}
        onContextMenu={options}
        style={{
          backgroundColor: c.active || c.checked ? "#C8DDEB" : "#1B2631",
          paddingHorizontal: 12,
          paddingVertical: 8,
          borderRadius: 6,
          minHeight: panel.agenda ? 48 : undefined,
          flexShrink: 0,
          maxWidth: panel.agenda && !group ? "100%" : undefined,
          justifyContent: "center",
        }}
      >
        <Text
          style={{
            fontSize: 15,
            color: c.active || c.checked ? "#171C20" : "#E8EDF0",
            numberOfLines: panel.agenda ? 1 : undefined,
          }}
        >
          {c.title}
        </Text>
      </View>
    );
  };
  const controls = panel.controls.length > 0 ? (
    <View
      testID="sports-controls"
      style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 4 }}
    >
      {panel.controls.map((control) => controlButton(control, false))}
    </View>
  ) : null;

  if (panel.agenda) {
    return (
      <View testID="sports-agenda-chrome">
        <Scroll horizontal scrollbar={false} style={{ height: 54, flexShrink: 0 }}>
          <View
            testID="sports-agenda-groups"
            style={{ flexDirection: "row", gap: 6, paddingHorizontal: 12 }}
          >
            {panel.groups.map((group) => controlButton(group, true))}
          </View>
        </Scroll>
        <View testID="sports-agenda-actions" style={{ paddingHorizontal: 12 }}>
          {controls}
        </View>
      </View>
    );
  }

  return (
    <View
      testID="sports-header"
      style={{
        flex: 1,
        gap: 6,
      }}
    >
      {panel.league ? (
        <Text style={{ fontSize: 13, color: "#8EC0E4" }}>{panel.league}</Text>
      ) : null}
      <Text testID="sports-focused-event" style={{ fontSize: 20, color: "#F5F3EE" }}>
        {panel.focusedTitle || panel.title}
      </Text>
      {panel.eventTime ? (
        <Text testID="sports-event-time" style={{ fontSize: 14, color: "#C4CFD6" }}>
          {panel.eventTime}
        </Text>
      ) : null}
      {panel.watchState ? (
        <Text testID="sports-watch-state" style={{ fontSize: 14, color: "#C4CFD6" }}>
          {panel.watchState}
        </Text>
      ) : null}
      {panel.okHint ? (
        <Text testID="sports-ok-hint" style={{ fontSize: 13, color: "#F5F3EE" }}>
          {panel.okHint}
        </Text>
      ) : null}
      {panel.fixtureStatus ? (
        <Text testID="sports-fixture-status" style={{ fontSize: 13, color: "#F0B5AC" }}>
          {panel.fixtureStatus}
        </Text>
      ) : null}
      {controls}
    </View>
  );
}
