import { Text, View, type ViewRef } from "nsh";

export interface DefaultConfirmationButton {
  testID?: string;
  label: string;
  background: string;
  color: string;
  focused: boolean;
  disabled: boolean;
  ref?: (node: ViewRef | null) => void;
  onLayout?: () => void;
  onPress: () => void;
}

export interface DefaultConfirmationLayout {
  titleID?: string;
  titleLines?: number;
  bodyLines?: number;
  actionRowID?: string;
  separateLast?: boolean;
  focusable?: boolean;
  regularButtons?: boolean;
  buttonLines?: number;
}

export interface DefaultConfirmationProps {
  title: string;
  body: string;
  fontFamily: string;
  titleSize: number;
  titleColor: string;
  titleMedium: boolean;
  bodySize: number;
  bodyColor: string;
  buttonSize: number;
  buttonHeight: number;
  buttonPadding: number;
  buttonRadius: number;
  gap: number;
  actionGap: number;
  actionTop: number;
  buttons: readonly DefaultConfirmationButton[];
  layout?: DefaultConfirmationLayout;
}

export function DefaultConfirmation(frame: DefaultConfirmationProps) {
  const layout = frame.layout ?? {};
  const renderButton = (button: DefaultConfirmationButton) => {
    return (
      <View
        testID={button.testID}
        ref={button.ref}
        onLayout={button.onLayout}
        accessible
        focusable={layout.focusable}
        role="button"
        accessibilityLabel={button.label}
        accessibilityState={{ selected: button.focused, disabled: button.disabled }}
        disabled={button.disabled}
        onPress={button.onPress}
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
            fontWeight: layout.regularButtons ? "400" : "500",
            numberOfLines: layout.buttonLines,
            textOverflow: layout.buttonLines ? "ellipsis" : undefined,
            color: button.color,
            textAlign: "center",
          }}
        >
          {button.label}
        </Text>
      </View>
    );
  };
  const row = layout.separateLast ? frame.buttons.slice(0, -1) : frame.buttons;
  const last = layout.separateLast ? frame.buttons[row.length] : undefined;
  return (
    <View testID="tsx-confirmation" style={{ gap: frame.gap }}>
      <Text
        testID={layout.titleID}
        style={{
          fontFamily: frame.fontFamily,
          numberOfLines: layout.titleLines ?? (frame.titleMedium ? undefined : 1),
          fontSize: frame.titleSize,
          fontWeight: frame.titleMedium ? "500" : "400",
          color: frame.titleColor,
        }}
      >
        {frame.title}
      </Text>
      <Text style={{
        fontFamily: frame.fontFamily, fontSize: frame.bodySize, color: frame.bodyColor,
        numberOfLines: layout.bodyLines,
      }}>
        {frame.body}
      </Text>
      <View testID={layout.actionRowID} style={{
        flexDirection: "row", flexWrap: "wrap", gap: frame.actionGap, paddingTop: frame.actionTop,
      }}>
        {row.map(renderButton)}
      </View>
      {last ? renderButton(last) : null}
    </View>
  );
}
