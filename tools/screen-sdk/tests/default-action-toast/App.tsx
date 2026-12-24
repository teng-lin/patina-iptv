import { mount, signal, Text, View } from "nsh";
import { DefaultActionToast } from "patina-sdk";

mount(() => {
  const presses = signal(0);
  return (
    <View>
      {DefaultActionToast({
        text: "Removed Cedar", label: "Undo", selected: true, focusable: true,
        scale: 1, bodySize: 16, fontFamily: "System", textColor: "#eeeeee",
        radius: 8, targetSize: 48, background: "#224466", foreground: "#ffffff",
        hover: "#336699", onPress: () => presses.set(presses() + 1),
      })}
      <Text>{() => "Presses " + presses()}</Text>
    </View>
  );
});
