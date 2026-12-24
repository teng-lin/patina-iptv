import { mount, signal, Text, View } from "nsh";
import { DefaultInspect } from "patina-sdk";

const history = signal("Start");
const deeper = signal(true);

mount(() => (
  <View style={{ flex: 1, paddingHorizontal: 48, paddingVertical: 24 }}>
    {() => DefaultInspect({
      title: "Inspect", windowLabel: "Today", disclaimer: "Sample only", busyLabel: "Checking",
      error: "Missing listing", currentSummary: "One channel", emptySamples: "No samples",
      back: deeper() ? { label: "Back", onPress: () => { history.set(history() + " back"); deeper.set(false); } } : undefined,
      close: { label: "Close", onPress: () => history.set(history() + " close") },
    })}
    <Text>{() => history()}</Text>
  </View>
));
