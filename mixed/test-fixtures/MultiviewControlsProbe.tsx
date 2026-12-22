import { nativeModule, signal, Text, View } from "nsh";
import type { MultiviewControlsFrame } from "../native";
import { MultiviewControls } from "../Multiview";

const { MultiviewPilot } = nativeModule<typeof import("../native")>("patina/desktop");
let saved: (() => Promise<boolean>) | undefined;
let savedExit: (() => Promise<boolean>) | undefined;
const result = signal("");

export function multiviewControlsProbe(frame: MultiviewControlsFrame) {
  const command = (action: number) => {
    const { mount, version } = frame;
    return () => MultiviewPilot.sendControl({ mount, version, action });
  };
  const remove = frame.buttons.find((button) => button.id === "multiview-remove");
  const size = frame.buttons.find((button) => button.id === "multiview-size");
  const add = frame.buttons.find((button) => button.id === "multiview-add");
  const exit = frame.buttons.find((button) => button.id === "multiview-exit");
  return <>
    {MultiviewControls(frame)}
    {remove ? <View testID="capture-multiview-remove" onPress={() => {
      saved = command(remove.action);
      result.set("captured-remove");
    }}><Text>Capture</Text></View> : null}
    {size ? <View testID="double-multiview-size" onPress={async () => {
      const send = command(size.action);
      const [first, second] = await Promise.all([send(), send()]);
      result.set(`size-${first}-${second}`);
    }}><Text>Double</Text></View> : null}
    {add && exit ? <View testID="multiview-add-then-exit" onPress={async () => {
      const [first, second] = await Promise.all([command(add.action)(), command(exit.action)()]);
      result.set(`add-exit-${first}-${second}`);
    }}><Text>Add then exit</Text></View> : null}
    {exit ? <>
      <View testID="capture-multiview-exit" onPress={() => {
        savedExit = command(exit.action);
        result.set("captured-exit");
      }}><Text>Capture exit</Text></View>
      <View testID="replay-multiview-exit" onPress={async () => {
        if (!savedExit) throw new Error("Capture the Exit command first");
        result.set(`exit-replay-${await savedExit()}`);
      }}><Text>Replay exit</Text></View>
      <View testID="replay-multiview-remove" onPress={async () => {
        if (!saved) throw new Error("Capture a tile command first");
        result.set(`remove-replay-${await saved()}`);
      }}><Text>Replay</Text></View>
      {() => <Text testID={result()}>Probe result</Text>}
    </> : null}
  </>;
}
