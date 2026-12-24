import { mount, signal, Text, View } from "nsh";
import { DefaultPlayerPanels, DefaultStatus } from "patina-sdk";

const presses = signal("Start");
const record = (name: string) => presses.set(presses() + " " + name);
mount(() => (
  <View style={{ flex: 1 }}>
    <DefaultPlayerPanels focusFill="#123456" focusBorder="#654321" actions={[
      { label: "Controls", focused: true, disabled: false, onPress: () => record("C") },
      { label: "Tiles", description: "Explain limit", focused: false, disabled: true,
        onPress: () => record("T") },
    ]} />
    <Text>{() => presses()}</Text>
    <DefaultStatus panelBg="#131415" textColor="#ffffff" secondaryColor="#cccccc"
      castEnded="Cast done" castBottom={12} castPx={10} castPy={6} castFontSize={14}
      waiting="Waiting" waitingPx={10} waitingPy={6} waitingFontSize={14}
      cardTitle="Interrupted" cardMessage="Try again" cardDetail={<Text>Sample detail</Text>}
      cardGap={5} cardPx={16} cardPy={12} cardTitleSize={20} cardMessageSize={16}
      actionLabel="Retry" actionSelected actionDisabled={false} actionBg="#112233"
      actionBorder="#ddccbb" actionFontSize={16} radius={6} radiusLarge={10}
      onRetry={() => record("R")} />
  </View>
));
