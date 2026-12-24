import { mount, signal, Text, View } from "nsh";
import { DefaultRailItem } from "patina-sdk";

const presses = signal("Start");
const layout = {
  icon: "", fontFamily: "sans-serif", iconSize: 20, textSize: 16,
  color: "#ffffff", height: 48, sideMargin: 6, margin: 3, padding: 10, gap: 8, radius: 7,
};

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultRailItem {...layout} label="River" expanded selected background="#123456"
      onPress={() => presses.set(presses() + " R")} />
    <DefaultRailItem {...layout} label="Hill" expanded={false} selected={false} background="#654321"
      onPress={() => presses.set(presses() + " H")} />
    <Text>{() => presses()}</Text>
  </View>
));
