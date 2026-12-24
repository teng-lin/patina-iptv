import { mount, signal, Text, View } from "nsh";
import { DefaultChannelPreview } from "patina-sdk";

function Preview() {
  const swipe = signal(false);
  return (
    <View style={{ flex: 1 }}>
      {() => DefaultChannelPreview({
        channel: swipe() ? "Field 2" : "Field 1",
        title: swipe() ? "Doubles" : "Singles",
        times: "10:00 – 11:00",
        swipe: swipe(),
        channelSize: 16,
        titleSize: 20,
        textColor: "#ffffff",
        secondaryColor: "#cccccc",
        fontFamily: "sans-serif",
      })}
      <Text testID="switch-mode" onPress={() => swipe.set(!swipe())}>Switch mode</Text>
    </View>
  );
}

mount(Preview);
