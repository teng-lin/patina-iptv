import { mount, signal, Text, View } from "nsh";
import { DefaultMissing, type DefaultMissingProps } from "patina-sdk";

const log = signal("Start");
const banner: DefaultMissingProps = {
  summary: "Two unavailable", scale: 1.5, textScale: 1, disabled: false, showActions: true,
  review: { label: "Review", onPress: () => log.set(log() + " R") },
  dismiss: { label: "Dismiss", onPress: () => log.set(log() + " D") },
};

mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultMissing {...banner} />
    <DefaultMissing {...banner} summary="Waiting" disabled scale={0} dismiss={undefined}
      review={{ label: "Pending", onPress: () => log.set("Unexpected") }} />
    <DefaultMissing {...banner} summary="Compact" showActions={false}
      review={{ label: "Hidden", onPress: () => log.set("Unexpected") }} />
    <Text>{() => log()}</Text>
  </View>
));
