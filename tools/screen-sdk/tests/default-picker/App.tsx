import { mount, signal, Text, View } from "nsh";
import { DefaultPickerTitle, DefaultPickerActions } from "patina-sdk";

const log = signal("Start");
const size = { scale: 1, textScale: 1 };
const labels = { ...size, accent: "#123456", currentLabel: "Assigned" };
const row = { detail: "", current: false, focused: false, disabled: false };

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultPickerTitle {...size} guide title="Guide" info="River" hint="Choose a listing" />
    <DefaultPickerActions {...labels} guide actions={[
      { ...row, title: "Hill", detail: "Local", current: true, onPress: () => log.set(log() + " H") },
      { ...row, title: "Valley", focused: true, disabled: true },
    ]} />
    <DefaultPickerTitle {...size} guide={false} title="Channels" info="Hidden" hint="Unused" />
    <DefaultPickerActions {...labels} guide={false} actions={[
      { ...row, title: "Clear", focused: true, onPress: () => log.set(log() + " C") },
      { ...row, title: "Close" },
    ]} />
    <Text>{() => log()}</Text>
  </View>
));
