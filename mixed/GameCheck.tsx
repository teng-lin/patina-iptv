import { nativeModule, Text, View } from "nsh";

import type { GameCheckFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

const { GameCheckPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export async function gameCheckFrame() {
  return GameCheckPilot.frame();
}

export function GameCheck(panel: GameCheckFrame) {
  if (!panel.visible) return null;
  const send = (answer: "later" | "yes" | "no") =>
    GameCheckPilot.send({
      mount: panel.mount,
      revision: panel.revision,
      answer,
    });

  const button = (
    id: string,
    answer: "later" | "yes" | "no",
    label: string,
  ) => {
    const selected = panel.focus === answer;
    const highlighted = panel.showFocus && selected;
    return (
      <View
        testID={id}
        accessible
        role="button"
        accessibilityState={{ selected }}
        accessibilityLabel={label}
        onPress={() => send(answer)}
        style={{
          flexShrink: 1,
          backgroundColor: highlighted
            ? PATINA_THEME.focusedCell
            : PATINA_THEME.restingBg,
          paddingHorizontal: 14,
          paddingVertical: 10,
          borderRadius: 6,
        }}
      >
        <Text
          style={{
            fontSize: 16,
            color: highlighted
              ? PATINA_THEME.focusedText
              : PATINA_THEME.listText,
          }}
        >
          {label}
        </Text>
      </View>
    );
  };

  return (
    <View
      testID="game-check"
      accessible
      role="dialog"
      accessibilityLabel={panel.question}
      style={{
        position: "absolute",
        right: panel.marginRight,
        bottom: panel.marginBottom,
        width: panel.width,
        maxWidth: panel.maxWidth,
        backgroundColor: "#141D26",
        borderRadius: 12,
        padding: 20,
        gap: 8,
        pointerEvents: "auto",
      }}
    >
      <Text style={{ fontSize: 16, color: PATINA_THEME.secondaryText }}>{panel.caption}</Text>
      <Text style={{ fontSize: 22, color: PATINA_THEME.brightText }}>{panel.question}</Text>
      <Text testID="game-check-explanation" style={{ fontSize: 18, color: PATINA_THEME.listText }}>
        {panel.explanation}
      </Text>
      {panel.listing ? (
        <Text testID="game-check-listing" style={{ fontSize: 16, color: PATINA_THEME.secondaryText }}>
          {panel.listing}
        </Text>
      ) : null}
      <Text style={{ fontSize: 18, color: PATINA_THEME.listText }}>{panel.saveNote}</Text>
      <View
        testID="game-check-buttons"
        style={{
          flexDirection: panel.stacked ? "column" : "row",
          marginTop: 8,
          gap: 10,
        }}
      >
        {button("game-check-later", "later", panel.laterLabel)}
        {button("game-check-yes", "yes", panel.yesLabel)}
        {button("game-check-no", "no", panel.noLabel)}
      </View>
    </View>
  );
}
