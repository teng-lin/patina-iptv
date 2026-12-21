import { nativeModule, Scroll, Text, View } from "nsh";

import type { SportsFrame, SportsItem } from "./native";

const { SportsPilot } =
  nativeModule<typeof import("./native")>("patina/pilot");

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
          accessibilityState={{ checked: panel.scores_visible }}
          accessibilityLabel={panel.scores_label}
          onPress={() => send(panel.toggle_scores)}
          style={{
            backgroundColor: panel.scores_visible ? "#C8DDEB" : "#1B2631",
            padding: 8,
            borderRadius: 6,
          }}
        >
          <Text
            style={{
              fontSize: 16,
              color: panel.scores_visible ? "#171C20" : "#E8EDF0",
            }}
          >
            {panel.scores_label}
          </Text>
        </View>
        <Scroll testID="sports-group-list" style={{ flex: 1 }} contentStyle={{ gap: 4 }}>
          {panel.groups.map(groupButton)}
        </Scroll>
      </View>
      <Scroll testID="sports-event-list" style={{ flex: 1 }} contentStyle={{ gap: 6 }}>
        <Text style={{ fontSize: 18, color: "#E8EDF0" }}>{panel.title}</Text>
        {panel.events.map(eventRow)}
      </Scroll>
    </View>
  );
}
