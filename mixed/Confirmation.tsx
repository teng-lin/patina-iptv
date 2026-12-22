import { Text, View } from "nsh";
import type { DialogCommand, DialogFrame } from "./native";
import { revealAfterLayout } from "./SettingsPageView";

export function Confirmation(frame: DialogFrame, send: (command: DialogCommand) => void) {
  if (frame.mount === 0) return null;
  return ConfirmationBody(frame, (action) => send({ mount: frame.mount, version: frame.version, action }));
}

type BodyLayout = {
  titleID?: string;
  titleLines?: number;
  bodyLines?: number;
  actionRowID?: string;
  separateLast?: boolean;
  focusable?: boolean;
  regularButtons?: boolean;
  buttonLines?: number;
};

export function ConfirmationBody(frame: DialogFrame, send: (action: number) => void, layout: BodyLayout = {}) {
  const renderButton = (button: DialogFrame["buttons"][number], action: number) => {
    const reveal = revealAfterLayout(button.focused ? "nearest" : undefined);
    return (
      <View
        testID={button.id || undefined}
        ref={reveal.ref}
        onLayout={reveal.onLayout}
        accessible
        focusable={layout.focusable}
        role="button"
        accessibilityLabel={button.label}
        accessibilityState={{ selected: button.focused, disabled: button.disabled }}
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
      {last ? renderButton(last, row.length) : null}
    </View>
  );
}
