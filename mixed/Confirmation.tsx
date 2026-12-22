import { Text, View } from "nsh";
import type { DialogCommand, DialogFrame } from "./native";
import { revealAfterLayout } from "./SettingsPageView";

export function Confirmation(frame: DialogFrame, send: (command: DialogCommand) => void) {
  if (frame.mount === 0) return null;
  return (
    <View testID="tsx-confirmation" style={{ gap: frame.gap }}>
      <Text
        style={{
          fontFamily: frame.fontFamily,
          numberOfLines: frame.titleMedium ? undefined : 1,
          fontSize: frame.titleSize,
          fontWeight: frame.titleMedium ? "500" : "400",
          color: frame.titleColor,
        }}
      >
        {frame.title}
      </Text>
      <Text style={{ fontFamily: frame.fontFamily, fontSize: frame.bodySize, color: frame.bodyColor }}>
        {frame.body}
      </Text>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: frame.actionGap, paddingTop: frame.actionTop }}>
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
              accessibilityState={{ selected: button.focused, disabled: button.disabled }}
              disabled={button.disabled}
              onPress={() => send({ mount: frame.mount, version: frame.version, action })}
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
    </View>
  );
}
