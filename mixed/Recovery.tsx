import { nativeModule } from "nsh";
import type { RecoveryFrame } from "./native";
import { presentation } from "./Presentation";
import { revealAfterLayout } from "./SettingsPageView";

const { RecoveryPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function StartupRecovery(frame: RecoveryFrame) {
  if (!frame.open || frame.mount === 0) return null;
  const { mount, version } = frame;
  const send = (action: number) => RecoveryPilot.send({ mount, version, action });

  return presentation().DefaultRecovery({
    fontFamily: frame.fontFamily,
    bodySize: frame.bodySize,
    errorColor: frame.errorColor,
    buttonSize: frame.buttonSize,
    buttonHeight: frame.buttonHeight,
    buttonPadding: frame.buttonPadding,
    buttonRadius: frame.buttonRadius,
    gap: frame.gap,
    actionGap: frame.actionGap,
    buttons: frame.buttons.map((button, action) => {
      const reveal = revealAfterLayout(button.focused ? "nearest" : undefined);
      return {
        testID: button.id,
        label: button.label,
        background: button.background,
        color: button.color,
        focused: button.focused,
        disabled: button.disabled,
        busy: button.busy,
        expanded: button.expanded,
        ref: reveal.ref,
        onLayout: reveal.onLayout,
        onPress: () => send(action),
      };
    }),
    retryFailed: frame.retryFailed,
    notice: frame.notice,
  });
}

// Rust supplies one typed frame from the primary window when ordinary recovery
// controls are active (never for UseFileKey or raw-path details).
export function startupRecoveryChrome(frame: RecoveryFrame) {
  return StartupRecovery(frame);
}
