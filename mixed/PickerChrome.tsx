import { nativeModule, View } from "nsh";
import type { PickerChromeCommand, PickerChromeFrame } from "./native";
import { presentation } from "./Presentation";

const { PickerChrome } = nativeModule<typeof import("./native")>("patina/desktop");

type Send = (command: PickerChromeCommand) => void;

export function PickerTitle(panel: PickerChromeFrame, guide: boolean) {
  if (!panel.open) return null;
  const { scale, textScale, title, info, hint } = panel;
  return presentation().DefaultPickerTitle({ guide, scale, textScale, title, info, hint });
}

export function PickerActions(panel: PickerChromeFrame, guide: boolean, send: Send) {
  if (!panel.open) return null;
  const { surface, mount, version, scale, textScale, accent, currentLabel } = panel;
  return presentation().DefaultPickerActions({
    guide, scale, textScale, accent, currentLabel,
    actions: panel.actions.map(({ action, title, detail, current, focused, disabled }) => ({
      title, detail, current, focused, disabled,
      onPress: mount === 0 || disabled ? undefined : () => send({ surface, mount, version, action }),
    })),
  });
}

// Each host mounts the title and actions around its original native content.
// Rust supplies the localized labels, focus, and allowed commands.
export function pickerChromeRenderers(guide: boolean) {
  const send: Send = command => guide ? PickerChrome.guideSend(command) : PickerChrome.channelSend(command);
  return {
    title: (frame: PickerChromeFrame) => (
      <View testID={guide ? "tsx-guide-assign-title" : "tsx-channel-picker-title"}>
        {PickerTitle(frame, guide)}
      </View>
    ),
    actions: (frame: PickerChromeFrame) => (
      <View testID={guide ? "tsx-guide-assign-actions" : "tsx-channel-picker-actions"}>
        {PickerActions(frame, guide, send)}
      </View>
    ),
  };
}
