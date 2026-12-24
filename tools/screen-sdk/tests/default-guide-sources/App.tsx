import { mount, signal, Text, View, type TextStyle } from "nsh";
import { DefaultGuideSourcesHeader, DefaultGuideSourcesModal } from "patina-sdk";

function Fixture() {
  const mode = signal("header");
  const label = (value: string) => (style: TextStyle) => <Text style={style}>{value}</Text>;
  return <View style={{ flex: 1 }}>
    <Text>{mode}</Text>
    {() => mode() === "header" ? DefaultGuideSourcesHeader({
      renderTitle: label("Fixture guide"), hint: "Choose", notice: "Warning",
      closeLabel: "Close", onClose: () => mode.set("actions"),
    }) : DefaultGuideSourcesModal({
      kind: mode() === "actions" ? "actions" : mode() === "confirm" ? "confirm" : "clear",
      renderTitle: label("Fixture sheet"),
      renderSubtitle: mode() === "actions" ? label("Origin") : undefined,
      renderStatus: mode() === "actions" ? label("Current") : undefined,
      renderBody: mode() === "actions" ? undefined : label("Continue?"),
      onDismiss: () => mode.set("header"),
      actions: mode() === "actions" ? [{
        id: "shift", title: "Shift", focused: true, destructive: false,
        onPress: () => mode.set("confirm"),
        onStepDown: () => mode.set("clear"), onStepUp: () => mode.set("confirm"),
      }] : [{
        id: "remove", title: "Remove", focused: true, destructive: true,
        onPress: () => mode.set("actions"),
      }],
    })}
  </View>;
}
mount(Fixture);
