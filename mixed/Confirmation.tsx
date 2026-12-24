import type { DefaultConfirmationLayout } from "./DefaultConfirmation";
import type { DialogCommand, DialogFrame } from "./native";
import { presentation } from "./Presentation";
import { revealAfterLayout } from "./SettingsPageView";

export function Confirmation(frame: DialogFrame, send: (command: DialogCommand) => void) {
  const { mount, version } = frame;
  if (mount === 0) return null;
  return ConfirmationBody(frame, (action) => send({ mount, version, action }));
}

export function ConfirmationBody(
  frame: DialogFrame,
  send: (action: number) => void,
  layout: DefaultConfirmationLayout = {},
) {
  return presentation().DefaultConfirmation({
    title: frame.title,
    body: frame.body,
    fontFamily: frame.fontFamily,
    titleSize: frame.titleSize,
    titleColor: frame.titleColor,
    titleMedium: frame.titleMedium,
    bodySize: frame.bodySize,
    bodyColor: frame.bodyColor,
    buttonSize: frame.buttonSize,
    buttonHeight: frame.buttonHeight,
    buttonPadding: frame.buttonPadding,
    buttonRadius: frame.buttonRadius,
    gap: frame.gap,
    actionGap: frame.actionGap,
    actionTop: frame.actionTop,
    layout,
    buttons: frame.buttons.map((button, action) => {
      const { focused, disabled } = button;
      const reveal = revealAfterLayout(focused ? "nearest" : undefined);
      return {
        testID: button.id || undefined,
        label: button.label,
        background: button.background,
        color: button.color,
        focused,
        disabled,
        ref: reveal.ref,
        onLayout: reveal.onLayout,
        onPress: () => { if (!disabled) send(action); },
      };
    }),
  });
}
