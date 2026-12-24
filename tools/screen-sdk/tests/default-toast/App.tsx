import { mount, View } from "nsh";
import { DefaultToast, type DefaultToastProps } from "patina-sdk";

const toast: DefaultToastProps = {
  text: "Saved", testID: "toast-bubble", scale: 1, bodySize: 16,
  fontFamily: "sans-serif", textColor: "#123456", radius: 7,
};

mount(() => (
  <View style={{ flex: 1, alignItems: "flex-start" }}>
    <DefaultToast {...toast} />
    <DefaultToast {...toast} scale={2} testID="tsx-exit-confirmation" />
  </View>
));
