import { mount, signal, Text, View } from "nsh";
import { UiUpdates } from "./UiUpdates";
import { calls, enabled, finish, packaged } from "./fake";

mount(() => {
  const show = signal(true);
  const focused = signal(false);
  const request = signal(7);
  function control(id: string, press: () => void) {
    return <View testID={id} focusable={false} onPress={press}><Text>{id}</Text></View>;
  }
  return <View style={{gap: 10}}>
    {control("enable", () => enabled.set(true))}
    {control("package", () => packaged.set(true))}
    {control("toggle", () => show.set(!show()))}
    {control("host-focus", () => focused.set(!focused()))}
    {control("host-ok", () => request.set(request() + 1))}
    {control("ok", () => finish("ok"))}
    {control("fail", () => finish("fail"))}
    {control("none", () => finish("none"))}
    <Text>{"Calls " + calls().length + (calls() ? " · " + calls() : "") + "."}</Text>
    {() => show() ? UiUpdates({ focused, request }) : null}
  </View>;
});
