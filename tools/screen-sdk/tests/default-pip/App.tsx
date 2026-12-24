import { mount, signal, Text, View } from "nsh";
import { DefaultPip } from "patina-sdk";

const history = signal("Start");
const icon = '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><circle cx="5" cy="5" r="4"/></svg>';
const button = (label: string) => ({
  label, icon, onPress: () => history.set(history() + " " + label),
});
const badge = { id: "pip-muted", label: "Muted", icon };

mount(() => (
  <View style={{ flex: 1 }}>
    <View testID="video" style={{ height: 200 }}>
      <DefaultPip controls={{
        scrimBg: "#00000055", back: button("Return"), close: button("Close"),
        previous: button("Previous"), play: button("Play"), next: button("Next"),
        listen: button("Listen"),
      }} />
    </View>
    <View testID="closed" style={{ height: 200 }}>
      <DefaultPip badge={badge} />
    </View>
    <Text>{() => history()}</Text>
  </View>
));
