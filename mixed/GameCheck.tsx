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
  const send = (answer: "later" | "yes" | "no" | "find" | "expand") =>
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

  if (panel.matchday) {
    const maxWidth = Math.max(0, panel.maxWidth);
    const sheet = PATINA_THEME.brightText;
    return (
      <View
        style={{
          position: "absolute",
          left: 0,
          right: 0,
          bottom: panel.marginBottom,
          alignItems: "center",
          pointerEvents: "box-none",
        }}
      >
        {panel.hint ? (
          <View
            testID="game-switch-hint"
            accessible
            role="button"
            accessibilityLabel="Wrong channel? Change channel"
            onPress={() => send("expand")}
            class="hover:bg-[#285575]"
            style={{
              backgroundColor: "#14232DF2",
              borderRadius: 28,
              borderWidth: 1,
              borderColor: "#FFFFFF30",
              minHeight: 48,
              paddingHorizontal: 20,
              maxWidth,
              flexDirection: "row",
              alignItems: "center",
              gap: 12,
            }}
          >
            <Text style={{ fontSize: 16, color: sheet }}>Wrong channel?</Text>
            <Text
              style={{
                fontSize: 16,
                fontWeight: 600,
                color: PATINA_THEME.focusedCell,
              }}
            >
              Switch ›
            </Text>
          </View>
        ) : (
          <View
            testID="game-check"
            accessible
            role="dialog"
            accessibilityLabel={panel.question}
            style={{
              width: Math.min(panel.width, maxWidth),
              backgroundColor: "#141D26F7",
              borderRadius: 16,
              padding: 16,
              gap: 10,
            }}
          >
            <Text
              style={{
                fontSize: 16,
                color: PATINA_THEME.secondaryText,
                numberOfLines: 1,
              }}
            >
              {panel.caption}
            </Text>
            <Text
              style={{
                fontSize: 21,
                fontWeight: 600,
                color: sheet,
                numberOfLines: 2,
              }}
            >
              {panel.question}
            </Text>
            <View
              testID="game-check-buttons"
              style={{
                flexDirection: panel.stacked ? "column" : "row",
                gap: 8,
              }}
            >
              {button("game-check-later", "later", "Keep watching")}
              {button("game-check-yes", "yes", "Confirm channel")}
              {button("game-check-no", "no", panel.noLabel)}
            </View>
            <View
              testID="game-check-find"
              accessible
              role="button"
              accessibilityLabel={panel.findLabel}
              onPress={() => send("find")}
              class="hover:bg-[#FFFFFF20]"
              style={{
                minHeight: 48,
                justifyContent: "center",
                alignItems: "center",
                borderRadius: 9,
                backgroundColor: "#285575",
              }}
            >
              <Text style={{ fontSize: 17, fontWeight: 600, color: sheet }}>
                {panel.findLabel + "  ›"}
              </Text>
            </View>
          </View>
        )}
      </View>
    );
  }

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
      <Text style={{ fontSize: 16, color: PATINA_THEME.secondaryText }}>
        {panel.caption}
      </Text>
      <Text style={{ fontSize: 22, color: PATINA_THEME.brightText }}>
        {panel.question}
      </Text>
      <Text
        testID="game-check-explanation"
        style={{ fontSize: 18, color: PATINA_THEME.listText }}
      >
        {panel.explanation}
      </Text>
      {panel.listing ? (
        <Text
          testID="game-check-listing"
          style={{ fontSize: 16, color: PATINA_THEME.secondaryText }}
        >
          {panel.listing}
        </Text>
      ) : null}
      <Text style={{ fontSize: 18, color: PATINA_THEME.listText }}>
        {panel.saveNote}
      </Text>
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
      {panel.findLabel ? (
        <View
          testID="game-check-find"
          accessible
          role="button"
          accessibilityLabel={panel.findLabel}
          onPress={() => send("find")}
          class="hover:bg-[#FFFFFF20]"
          style={{
            minHeight: 44,
            justifyContent: "center",
            alignItems: "center",
            borderRadius: 8,
            backgroundColor: "#FFFFFF12",
          }}
        >
          <Text
            style={{
              fontSize: 16,
              fontWeight: 600,
              color: PATINA_THEME.brightText,
            }}
          >
            {panel.findLabel + "  ›"}
          </Text>
        </View>
      ) : null}
    </View>
  );
}
