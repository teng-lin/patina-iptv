import { mount, signal, Text, View } from "nsh";
import { DefaultOrganizationHeader, DefaultOrganizationControls } from "patina-sdk";

function Preview() {
  const mode = signal("screen");
  return <View>{() => {
    const screen = mode() === "screen";
    const panel = mode() === "panel";
    return <View>
      {DefaultOrganizationHeader({
        title: mode(), scope: screen ? "Groups" : "", caption: screen ? "Select" : "",
        empty: screen ? "No rows" : "", visibility: screen ? "Hidden" : "",
        scale: 1, titleSize: 24, buttonSize: 16, captionSize: 14,
        covered: panel, screen, inline: !screen && !panel,
        renderClose: screen ? () => <View testID="close" onPress={() => mode.set("inline")}><Text>Close</Text></View> : undefined,
      })}
      {DefaultOrganizationControls({
        scale: 1, panel, hasVisibility: screen,
        renderButtons: () => ["panel", "screen"].map(target =>
          <View testID={target + "-button"} onPress={() => mode.set(target)}><Text>{target + " mode"}</Text></View>),
      })}
    </View>;
  }}</View>;
}
mount(Preview);
