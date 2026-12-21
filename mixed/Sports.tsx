import { nativeModule, Scroll, Text, View } from "nsh";

import type { SportsFrame, SportsItem } from "./native";

const { SportsPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export async function sportsFrame(surface: number) {
  return SportsPilot.frame(surface);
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

  const groupButton = (g: SportsItem) => (
    <View
      testID={g.id}
      accessible
      role="tab"
      accessibilityState={{ selected: g.active }}
      accessibilityLabel={g.title}
      onPress={() => send(g.action)}
      style={{
        backgroundColor: g.active ? "#C8DDEB" : "#1B2631",
        padding: 8,
        borderRadius: 6,
      }}
    >
      <Text
        style={{
          fontSize: 16,
          color: g.active ? "#171C20" : "#E8EDF0",
        }}
      >
        {g.title}
      </Text>
    </View>
  );

  const controlButton = (c: SportsItem) => (
    <View
      testID={c.id}
      accessible
      role="button"
      accessibilityState={{ selected: c.active }}
      accessibilityLabel={c.title}
      onPress={() => send(c.action)}
      style={{
        backgroundColor: c.active ? "#C8DDEB" : "#1B2631",
        paddingHorizontal: 12,
        paddingVertical: 8,
        borderRadius: 6,
      }}
    >
      <Text
        style={{
          fontSize: 15,
          color: c.active ? "#171C20" : "#E8EDF0",
        }}
      >
        {c.title}
      </Text>
    </View>
  );

  const eventRow = (e: SportsItem) => (
    <View
      testID={e.id}
      accessible
      role="button"
      accessibilityState={{ selected: e.active }}
      accessibilityLabel={e.score ? `${e.title}, ${e.score}` : e.title}
      onPress={() => send(e.action)}
      style={{
        backgroundColor: e.active ? "#C8DDEB" : "#1B2631",
        padding: 10,
        borderRadius: 6,
        gap: 4,
      }}
    >
      <Text
        style={{
          fontSize: 16,
          color: e.active ? "#171C20" : "#E8EDF0",
        }}
      >
        {e.title}
      </Text>
      <Text
        style={{
          fontSize: 14,
          color: e.active ? "#171C20" : "#A0B0C0",
        }}
      >
        {e.score ? `${e.score} · ${e.subtitle}` : e.subtitle}
      </Text>
    </View>
  );

  return (
    <View
      testID="sports-pilot-content"
      style={{
        flex: 1,
        flexDirection: "row",
        gap: 16,
        padding: 16,
        backgroundColor: "#111820",
      }}
    >
      <View style={{ width: 220, gap: 6 }}>
        <View
          testID="sports-back"
          accessible
          role="button"
          accessibilityLabel="Back"
          onPress={() => send(panel.back)}
          style={{ backgroundColor: "#1B2631", padding: 8, borderRadius: 6 }}
        >
          <Text style={{ fontSize: 16, color: "#E8EDF0" }}>Back</Text>
        </View>
        <View
          testID="sports-scores-toggle"
          accessible
          role="switch"
          accessibilityState={{ checked: panel.scoresVisible }}
          accessibilityLabel={panel.scoresLabel}
          onPress={() => send(panel.toggleScores)}
          style={{
            backgroundColor: panel.scoresVisible ? "#C8DDEB" : "#1B2631",
            padding: 8,
            borderRadius: 6,
          }}
        >
          <Text
            style={{
              fontSize: 16,
              color: panel.scoresVisible ? "#171C20" : "#E8EDF0",
            }}
          >
            {panel.scoresLabel}
          </Text>
        </View>
        <Scroll testID="sports-group-list" style={{ flex: 1 }} contentStyle={{ gap: 4 }}>
          {panel.groups.map(groupButton)}
        </Scroll>
      </View>
      <View style={{ flex: 1, gap: 10 }}>
        <View
          testID="sports-header"
          style={{
            backgroundColor: "#16202A",
            padding: 12,
            borderRadius: 8,
            gap: 4,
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
          {panel.fixtureStatus ? (
            <Text testID="sports-fixture-status" style={{ fontSize: 13, color: "#F0B5AC" }}>
              {panel.fixtureStatus}
            </Text>
          ) : null}
          {panel.controls.length > 0 ? (
            <View
              testID="sports-controls"
              style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 4 }}
            >
              {panel.controls.map(controlButton)}
            </View>
          ) : null}
        </View>
        <Scroll testID="sports-event-list" style={{ flex: 1 }} contentStyle={{ gap: 6 }}>
          <Text style={{ fontSize: 18, color: "#E8EDF0" }}>{panel.title}</Text>
          {panel.events.length > 0 ? (
            panel.events.map(eventRow)
          ) : panel.emptyMessage ? (
            <Text testID="sports-empty" style={{ fontSize: 16, color: "#C4CFD6" }}>
              {panel.emptyMessage}
            </Text>
          ) : null}
        </Scroll>
      </View>
    </View>
  );
}
