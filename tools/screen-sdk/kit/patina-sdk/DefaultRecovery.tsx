import { Text, View, type ViewRef } from "nsh";

export type DefaultRecoveryButton = Readonly<{
  testID: string;
  label: string;
  background: string;
  color: string;
  focused: boolean;
  disabled: boolean;
  busy: boolean;
  expanded?: boolean | null;
  ref?: (node: ViewRef | null) => void;
  onLayout?: () => void;
  onPress: () => void;
}>;

export type DefaultRecoveryProps = Readonly<{
  fontFamily: string;
  bodySize: number;
  errorColor: string;
  buttonSize: number;
  buttonHeight: number;
  buttonPadding: number;
  buttonRadius: number;
  gap: number;
  actionGap: number;
  buttons: readonly DefaultRecoveryButton[];
  retryFailed?: string | null;
  notice?: string | null;
}>;

/** Startup recovery actions and notices. The host owns focus reveal and dispatch. */
export function DefaultRecovery(props: DefaultRecoveryProps) {
  return (
    <View testID="tsx-startup-recovery" style={{ gap: props.gap }}>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: props.actionGap }}>
        {props.buttons.map(button => (
          <View
            testID={button.testID}
            ref={button.ref}
            onLayout={button.onLayout}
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
            onPress={button.onPress}
            style={{
              backgroundColor: button.background,
              borderRadius: props.buttonRadius,
              minHeight: props.buttonHeight,
              maxWidth: "100%",
              paddingHorizontal: props.buttonPadding,
              alignItems: "center",
              justifyContent: "center",
            }}
          >
            <Text
              style={{
                fontFamily: props.fontFamily,
                fontSize: props.buttonSize,
                fontWeight: "500",
                color: button.color,
                textAlign: "center",
              }}
            >
              {button.label}
            </Text>
          </View>
        ))}
      </View>

      {props.retryFailed ? (
        <Text
          role="alert"
          style={{
            fontFamily: props.fontFamily,
            fontSize: props.bodySize,
            color: props.errorColor,
          }}
        >
          {props.retryFailed}
        </Text>
      ) : null}

      {props.notice ? (
        <Text
          testID="store-recovery-error"
          role="alert"
          style={{
            fontFamily: props.fontFamily,
            fontSize: props.bodySize,
            color: props.errorColor,
          }}
        >
          {props.notice}
        </Text>
      ) : null}
    </View>
  );
}
