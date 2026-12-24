import { nativeModule, Text } from "nsh";
import type { PlayerStatusFrame } from "./native";
import { presentation } from "./Presentation";

const { PlayerPanelsPilot } = nativeModule<typeof import("./native")>("patina/desktop");

export function PlayerStatus(frame: PlayerStatusFrame) {
  if (!frame.open) return null;
  const { surface, mount, version, cardTitle, actionLabel, actionDisabled } = frame;
  return presentation().DefaultStatus({
    panelBg: frame.panelBg,
    textColor: frame.textColor,
    secondaryColor: frame.secondaryColor,
    castEnded: frame.castEnded,
    castBottom: frame.castBottom,
    castPx: frame.castPx,
    castPy: frame.castPy,
    castFontSize: frame.castFontSize,
    waiting: frame.waiting,
    waitingPx: frame.waitingPx,
    waitingPy: frame.waitingPy,
    waitingFontSize: frame.waitingFontSize,
    cardTitle,
    cardMessage: frame.cardMessage,
    // Keep diagnostic text in a host-rendered slot.
    cardDetail: cardTitle && frame.cardDetail ? (
      <Text style={{ fontSize: frame.cardDetailSize, color: frame.secondaryColor }}>
        {frame.cardDetail}
      </Text>
    ) : null,
    cardGap: frame.cardGap,
    cardPx: frame.cardPx,
    cardPy: frame.cardPy,
    cardTitleSize: frame.cardTitleSize,
    cardMessageSize: frame.cardMessageSize,
    actionLabel,
    actionSelected: frame.actionSelected,
    actionDisabled,
    actionBg: frame.actionBg,
    actionBorder: frame.actionBorder,
    actionFontSize: frame.actionFontSize,
    radius: frame.radius,
    radiusLarge: frame.radiusLarge,
    onRetry: () => {
      if (!cardTitle || !actionLabel || actionDisabled) return;
      PlayerPanelsPilot.sendStatus({ surface, mount, version });
    },
  });
}

// Rust supplies one typed frame per window from player_panels::mixed_status.
export function playerStatusChrome(frame: PlayerStatusFrame) {
  return PlayerStatus(frame);
}
