import { nativeModule, Text, View } from "nsh";
import type { PickerChromeCommand, PickerChromeFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const FONT = "Roboto, sans-serif";
const { PickerChrome } = nativeModule<typeof import("./native")>("patina/desktop");

type Send = (command: PickerChromeCommand) => void;

export function PickerTitle(panel: PickerChromeFrame, guide: boolean) {
  if (!panel.open) return null;
  const caption = {
    fontFamily: FONT,
    fontSize: 15 * panel.textScale,
    color: PATINA_THEME.secondaryText,
  };
  return (
    <View style={{ gap: 4 * panel.scale }}>
      <Text style={{
        numberOfLines: 1, fontFamily: FONT, fontSize: 22 * panel.textScale,
        color: PATINA_THEME.listText,
      }}>{panel.title}</Text>
      {guide ? <>
        <Text style={{ ...caption, numberOfLines: 1 }}>{panel.info}</Text>
        <Text style={caption}>{panel.hint}</Text>
      </> : null}
    </View>
  );
}

export function PickerActions(panel: PickerChromeFrame, guide: boolean, send: Send) {
  if (!panel.open) return null;
  const muted = panel.mount === 0;
  const press = (action: number) => send({
    surface: panel.surface,
    mount: panel.mount,
    version: panel.version,
    action,
  });
  return (
    <View style={{ flexDirection: guide ? "column" : "row", gap: (guide ? 4 : 12) * panel.scale }}>
      {panel.actions.map(action => {
        const disabled = muted || action.disabled;
        const textColor = action.disabled ? PATINA_THEME.disabledText
          : action.focused ? PATINA_THEME.focusedText : PATINA_THEME.listText;
        const detailColor = action.focused ? PATINA_THEME.focusedSecondary : PATINA_THEME.secondaryText;
        const backgroundColor = action.focused ? PATINA_THEME.focusedCell
          : guide ? "transparent" : PATINA_THEME.restingBg;
        return (
          <View
            testID={`picker-action-${action.action}`}
            accessible
            role={guide ? "option" : "button"}
            accessibilityLabel={action.title}
            accessibilityHint={action.detail || undefined}
            accessibilityState={{ selected: guide ? action.current : action.focused, disabled }}
            disabled={disabled}
            onPress={disabled ? undefined : () => press(action.action)}
            style={{
              flexDirection: "row", alignItems: "center", justifyContent: "space-between",
              minHeight: (guide ? 50 : 48) * panel.scale,
              paddingHorizontal: (guide ? 12 : 20) * panel.scale,
              borderRadius: 6, backgroundColor,
            }}
          >
            <View style={{ gap: 2 * panel.scale, ...(guide ? { flex: 1 } : {}) }}>
              <Text style={{
                numberOfLines: 1, fontFamily: FONT, fontSize: 20 * panel.textScale,
                color: textColor,
              }}>{action.title}</Text>
              {action.detail ? <Text style={{
                numberOfLines: 1, fontFamily: FONT, fontSize: 16 * panel.textScale,
                color: detailColor,
              }}>{action.detail}</Text> : null}
            </View>
            {guide && action.current ? <Text style={{
              fontFamily: FONT, fontSize: 15 * panel.textScale,
              color: action.focused ? PATINA_THEME.focusedText : panel.accent,
            }}>{panel.currentLabel}</Text> : null}
          </View>
        );
      })}
    </View>
  );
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
