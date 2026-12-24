import { mount, signal, Text, View } from "nsh";
import { UiUpdates } from "./UiUpdates";
import { calls, enabled, finish, packaged } from "./fake";

mount(() => {
  const show = signal(true);
  function control(id: string, press: () => void) {
    return <View testID={id} focusable={false} onPress={press}><Text>{id}</Text></View>;
  }
  return <View style={{gap: 10}}>
    {control("enable", () => enabled.set(true))}
    {control("package", () => packaged.set(true))}
    {control("toggle", () => show.set(!show()))}
    {control("ok", () => finish("ok"))}
    {control("fail", () => finish("fail"))}
    {control("none", () => finish("none"))}
    <Text>{"Calls " + calls().length + (calls() ? " · " + calls() : "") + "."}</Text>
    {() => show() ? UiUpdates() : null}
  </View>;
});
