import { mount, signal, Text, View } from "nsh";
import { DefaultInspect } from "patina-sdk";

const history = signal("Start");

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultInspect
      title="Inspect"
      windowLabel="Today"
      disclaimer="Sample only"
      busyLabel="Checking"
      error="Missing listing"
      currentSummary="One channel"
      emptySamples="No samples"
      back={{ label: "Back", onPress: () => history.set(history() + " back") }}
      close={{ label: "Close", onPress: () => history.set(history() + " close") }}
    />
    <Text>{() => history()}</Text>
  </View>
));
