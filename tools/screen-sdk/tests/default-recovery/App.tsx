import { mount, signal, Text, View } from "nsh";
import { DefaultRecovery } from "patina-sdk";

const presses = signal("Start");
const button = {
  color: "#ffffff", background: "#123456", focused: false, disabled: false, busy: false,
};

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultRecovery
      fontFamily="sans-serif" bodySize={16} errorColor="#ffaaaa"
      buttonSize={18} buttonHeight={48} buttonPadding={12} buttonRadius={8}
      gap={14} actionGap={8} retryFailed="Retry failed" notice="Library unavailable"
      buttons={[
        { ...button, testID: "retry", label: "Retry", focused: true,
          onPress: () => presses.set(presses() + " retry") },
        { ...button, testID: "details", label: "Details", expanded: false,
          onPress: () => presses.set(presses() + " details") },
        { ...button, testID: "busy", label: "Working", disabled: true, busy: true,
          onPress: () => presses.set("Unexpected") },
      ]}
    />
    <Text>{() => presses()}</Text>
  </View>
));
