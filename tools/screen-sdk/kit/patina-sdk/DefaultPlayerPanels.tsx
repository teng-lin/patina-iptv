import { Text, View } from "nsh";

export interface DefaultPlayerPanelAction {
  label: string;
  description?: string | null;
  focused: boolean;
  disabled: boolean;
  onPress: () => void;
}

export interface DefaultPlayerPanelsProps {
  actions: readonly DefaultPlayerPanelAction[];
  focusBorder: string;
  focusFill: string;
}

export function DefaultPlayerPanels(panel: DefaultPlayerPanelsProps) {
  if (panel.actions.length === 0) return null;
  return (
    <View testID="tsx-player-panel" style={{ flexDirection: "row", flexWrap: "wrap", gap: 10 }}>
      {panel.actions.map((action, index) => (
        <View
          testID={`player-panel-action-${index}`}
          accessible
          role="button"
          accessibilityLabel={action.label}
          accessibilityDescription={action.description ?? undefined}
          // Like the native pill, a dimmed Multiview action can be pressed to explain why.
          accessibilityState={{ selected: action.focused }}
          onPress={action.onPress}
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
