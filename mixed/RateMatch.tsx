import { nativeModule, Text, View } from "nsh";

import type { RateMatchFrame } from "./native";

const { RateMatchPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export async function rateMatchFrame() {
  return RateMatchPilot.frame();
}

export function RateMatch(panel: RateMatchFrame) {
  if (!panel.visible) return null;
  const send = (answer: "revert" | "keep") =>
    RateMatchPilot.send({
      mount: panel.mount,
      revision: panel.revision,
      answer,
    });

  const button = (
    answer: "revert" | "keep",
    label: string,
    selected: boolean,
  ) => (
    <View
      accessible
      role="button"
      accessibilityState={{ selected }}
      accessibilityLabel={label}
      onPress={() => send(answer)}
      style={{
        backgroundColor: selected ? "#C8DDEB" : "#1B2631",
        paddingHorizontal: 16,
        paddingVertical: 10,
        borderRadius: 6,
      }}
    >
      <Text
        style={{
          fontSize: 16,
          color: selected ? "#171C20" : "#E8EDF0",
        }}
      >
        {label}
      </Text>
    </View>
  );

  return (
    <View
      style={{
        position: "absolute",
        left: 0,
        right: 0,
        top: 0,
        bottom: 0,
        alignItems: "center",
        justifyContent: "center",
        pointerEvents: "box-none",
      }}
    >
      <View
        testID="keep-picture-mode"
        accessible
        role="dialog"
        accessibilityLabel={panel.question}
        style={{
          width: 560,
          backgroundColor: "#141D26",
          borderRadius: 12,
          padding: 20,
          gap: 12,
          pointerEvents: "auto",
        }}
      >
        <Text style={{ fontSize: 22, color: "#F5F3EE" }}>{panel.question}</Text>
        <Text testID="keep-picture-mode-countdown" style={{ fontSize: 17, color: "#D6DEE5" }}>
          {panel.message}
        </Text>
        <View style={{ flexDirection: "row", gap: 12 }}>
          {button("revert", panel.revertLabel, panel.focus === 0)}
          {button("keep", panel.keepLabel, panel.focus === 1)}
        </View>
      </View>
    </View>
  );
}
