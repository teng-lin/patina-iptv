import { mount, Scroll, signal, Text, View } from "nsh";
import { DefaultChooser } from "patina-sdk";

function Preview() {
  const result = signal("Choose");
  return (
    <View style={{ flex: 1 }}>
      <Text>{result}</Text>
      <Scroll testID="chooser-items" style={{ flex: 1 }}>
        {() => DefaultChooser({
          rowHeight: 48, rowGap: 2, rowInset: 12, fontSize: 18,
          rows: [
            {
              label: "Garden", checked: true, disabled: false, isAction: false,
              focused: result() === "Choose", onPress: () => result.set("Selected"),
            },
            {
              label: "Close", checked: false, disabled: false, isAction: true,
              focused: result() === "Selected", onPress: () => result.set("Closed"),
            },
            {
              label: "Unavailable", checked: false, disabled: true, isAction: false,
              focused: false, onPress: () => result.set("Unexpected"),
            },
          ],
        })}
      </Scroll>
    </View>
  );
}

mount(Preview);
