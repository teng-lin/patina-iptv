import { mount, signal, Text, View } from "nsh";
import { DefaultLibrary, type DefaultLibraryProps } from "patina-sdk";

const log = signal("Start");
const panel: DefaultLibraryProps = {
  testID: "library", kicker: "Setup", title: "Library", subtitle: "Choose items",
  warning: "Check selection", warningTestID: "library-warning",
  rows: [
    { id: "library-row", title: "Channels", subtitle: "Local list", value: "12",
      note: "Included", focused: true, disabled: false, onPress: () => log.set(log() + " row") },
  ],
  actions: [
    { id: "library-save", title: "Save", primary: true, focused: false, disabled: false,
      onPress: () => log.set(log() + " save") },
    { id: "library-clear", title: "Clear", primary: false, focused: false, disabled: true },
  ],
};

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultLibrary {...panel} />
    <Text>{() => log()}</Text>
  </View>
));
