import { mount, signal, Text, View } from "nsh";
import { DefaultConfirmation, type DefaultConfirmationProps } from "patina-sdk";

const presses = signal("Start");
const button = { color: "#ffffff", background: "#123456", focused: false, disabled: false };
const props: DefaultConfirmationProps = {
  title: "Leave room?", body: "Return to the lobby.", fontFamily: "sans-serif",
  titleSize: 20, titleColor: "#ffffff", titleMedium: true, bodySize: 16, bodyColor: "#cccccc",
  buttonSize: 16, buttonHeight: 48, buttonPadding: 8, buttonRadius: 6,
  gap: 8, actionGap: 6, actionTop: 4,
  layout: {
    titleID: "question", titleLines: 4, bodyLines: 2, actionRowID: "choices",
    separateLast: true, focusable: true, regularButtons: true, buttonLines: 1,
  },
  buttons: [
    { ...button, label: "Leave", focused: true, onPress: () => presses.set(presses() + " L") },
    { ...button, label: "Wait", disabled: true, onPress: () => presses.set("Unexpected") },
    { ...button, label: "Stay", onPress: () => presses.set(presses() + " S") },
  ],
};

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultConfirmation {...props} />
    <Text>{() => presses()}</Text>
  </View>
));
