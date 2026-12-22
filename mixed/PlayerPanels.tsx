import { nativeModule, Text, View } from "nsh";
import type { PlayerPanelFrame } from "./native";

const { PlayerPanelsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function PlayerPanels(panel: PlayerPanelFrame) {
  if (panel.actions.length === 0) return null;
  return (
    <View testID="tsx-player-panel" style={{ flexDirection: "row", flexWrap: "wrap", gap: 10 }}>
      {panel.actions.map((action) => (
        <View
          testID={`player-panel-action-${action.action}`}
          accessible
          role="button"
          accessibilityLabel={action.label}
          accessibilityDescription={action.description ?? undefined}
          // Like the native pill, a dimmed Multiview action can be pressed to explain why.
          accessibilityState={{ selected: action.focused }}
          onPress={() => PlayerPanelsPilot.send({
            surface: panel.surface,
            mount: panel.mount,
            version: panel.version,
            action: action.action,
          })}
          style={{
            paddingHorizontal: 14,
            paddingVertical: 8,
            borderRadius: 6,
            borderWidth: 2,
            borderColor: action.focused ? panel.focusBorder : "transparent",
            backgroundColor: action.focused ? panel.focusFill : "#ffffff16",
          }}
        >
          <Text style={{ fontSize: 15, color: action.disabled ? "#ffffff60" : "#ffffff" }}>
            {action.label}
          </Text>
        </View>
      ))}
    </View>
  );
}
