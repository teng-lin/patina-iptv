import { nativeModule, Text, View } from "nsh";
import type { RecoveryFrame } from "./native";
import { revealAfterLayout } from "./SettingsPageView";

const { RecoveryPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function StartupRecovery(frame: RecoveryFrame) {
  if (!frame.open || frame.mount === 0) return null;
  const send = (action: number) =>
    RecoveryPilot.send({
      mount: frame.mount,
      version: frame.version,
      action,
    });

  return (
    <View testID="tsx-startup-recovery" style={{ gap: frame.gap }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: frame.actionGap }}>
        {frame.buttons.map((button, action) => {
          const reveal = revealAfterLayout(button.focused ? "nearest" : undefined);
          return (
            <View
              testID={button.id}
              ref={reveal.ref}
              onLayout={reveal.onLayout}
              accessible
              role="button"
              accessibilityLabel={button.label}
              accessibilityState={{
                selected: button.focused,
                disabled: button.disabled,
                busy: button.busy,
                ...(button.expanded != null ? { expanded: button.expanded } : {}),
              }}
              disabled={button.disabled}
              onPress={() => send(action)}
              style={{
                backgroundColor: button.background,
                borderRadius: frame.buttonRadius,
                minHeight: frame.buttonHeight,
                maxWidth: "100%",
                paddingHorizontal: frame.buttonPadding,
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <Text
                style={{
                  fontFamily: frame.fontFamily,
                  fontSize: frame.buttonSize,
                  fontWeight: "500",
                  color: button.color,
                  textAlign: "center",
                }}
              >
                {button.label}
              </Text>
            </View>
          );
        })}
      </View>

      {frame.retryFailed ? (
        <Text
          role="alert"
          style={{
            fontFamily: frame.fontFamily,
            fontSize: frame.bodySize,
            color: frame.errorColor,
          }}
        >
          {frame.retryFailed}
        </Text>
      ) : null}

      {frame.notice ? (
        <Text
          testID="store-recovery-error"
          role="alert"
          style={{
            fontFamily: frame.fontFamily,
            fontSize: frame.bodySize,
            color: frame.errorColor,
          }}
        >
          {frame.notice}
        </Text>
      ) : null}
    </View>
  );
}

// Rust supplies one typed frame from the primary window when ordinary recovery
// controls are active (never for UseFileKey or raw-path details).
export function startupRecoveryChrome(frame: RecoveryFrame) {
  return StartupRecovery(frame);
}
