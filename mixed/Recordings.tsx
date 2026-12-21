import { nativeModule, Text, View } from "nsh";

import type { RecordingsActionItem, RecordingsFrame } from "./native";

const { RecordingsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function Recordings(panel: RecordingsFrame) {
  if (!panel.open) return null;

  const send = (action: number) =>
    RecordingsPilot.send({
      surface: panel.surface,
      mount: panel.mount,
      version: panel.version,
      action,
    });

  const button = (
    id: string,
    title: string,
    action: number,
    opts?: { disabled?: boolean; destructive?: boolean },
  ) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={title}
      disabled={opts?.disabled}
      onPress={() => send(action)}
      style={{
        backgroundColor: opts?.destructive ? "#5A2424" : "#1B2631",
        padding: 8,
        borderRadius: 6,
      }}
    >
      <Text
        style={{
          fontSize: 15,
          color: opts?.disabled ? "#8094A8" : "#E8EDF0",
        }}
      >
        {title}
      </Text>
    </View>
  );

  const actionButton = (item: RecordingsActionItem) =>
    button(item.id, item.title, item.action, {
      disabled: item.disabled,
      destructive: item.destructive,
    });

  return (
    <View
      testID="recordings-pilot-header"
      style={{
        gap: 10,
        padding: 16,
        backgroundColor: "#141D26",
        borderBottomWidth: 1,
        borderColor: "#243240",
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
        {button("recordings-close", "Close", panel.close)}
        <Text testID="recordings-status-summary" style={{ fontSize: 17, color: "#E8EDF0" }}>
          {panel.statusSummary}
        </Text>
      </View>

      {panel.error ? (
        <Text testID="recordings-error" style={{ fontSize: 15, color: "#F28B82" }}>
          {panel.error}
        </Text>
      ) : null}

      {panel.confirmingDelete ? (
        <View
          testID="recordings-pilot-confirm"
          style={{ gap: 8, padding: 12, backgroundColor: "#1B2631", borderRadius: 8 }}
        >
          <Text style={{ fontSize: 16, color: "#E8EDF0" }}>{panel.confirmTitle}</Text>
          <Text style={{ fontSize: 15, color: "#B5C4D2" }}>{panel.confirmMessage}</Text>
          <View style={{ flexDirection: "row", gap: 10 }}>
            {button("recordings-confirm-cancel", "Cancel", panel.confirmCancel)}
            {button("recordings-confirm-delete", "Delete recording", panel.confirmDelete, {
              destructive: true,
            })}
          </View>
        </View>
      ) : panel.focusedTitle ? (
        <View testID="recordings-pilot-focused" style={{ gap: 8 }}>
          <Text style={{ fontSize: 16, color: "#E8EDF0" }}>
            {panel.focusedTitle} · {panel.focusedStatus}
          </Text>
          <View style={{ flexDirection: "row", gap: 8 }}>
            {panel.actions.map(actionButton)}
          </View>
        </View>
      ) : null}
    </View>
  );
}
