import { Text, View, type JSX } from "nsh";

export interface DefaultStatusProps {
  panelBg: string;
  textColor: string;
  secondaryColor: string;
  castEnded?: string | null;
  castBottom: number;
  castPx: number;
  castPy: number;
  castFontSize: number;
  waiting?: string | null;
  waitingPx: number;
  waitingPy: number;
  waitingFontSize: number;
  cardTitle?: string | null;
  cardMessage: string;
  cardDetail?: JSX.Element | null;
  cardGap: number;
  cardPx: number;
  cardPy: number;
  cardTitleSize: number;
  cardMessageSize: number;
  actionLabel?: string | null;
  actionSelected: boolean;
  actionDisabled: boolean;
  actionBg: string;
  actionBorder: string;
  actionFontSize: number;
  radius: number;
  radiusLarge: number;
  onRetry: () => void;
}

export function DefaultStatus(frame: DefaultStatusProps) {
  return (
    <View
      testID="tsx-player-status"
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
        alignItems: "center",
        justifyContent: "center",
        pointerEvents: "box-none",
      }}
    >
      {frame.castEnded ? (
        <View
          testID="cast-ended-status"
          style={{
            position: "absolute",
            left: 12,
            bottom: frame.castBottom,
            maxWidth: "90%",
            paddingHorizontal: frame.castPx,
            paddingVertical: frame.castPy,
            borderRadius: frame.radiusLarge,
            backgroundColor: frame.panelBg,
            pointerEvents: "none",
          }}
        >
          <Text
            style={{
              fontSize: frame.castFontSize,
              color: frame.textColor,
              pointerEvents: "none",
            }}
          >
            {frame.castEnded}
          </Text>
        </View>
      ) : null}

      {frame.waiting ? (
        <View
          style={{
            paddingHorizontal: frame.waitingPx,
            paddingVertical: frame.waitingPy,
            borderRadius: frame.radiusLarge,
            backgroundColor: frame.panelBg,
            pointerEvents: "none",
          }}
        >
          <Text
            style={{
              fontSize: frame.waitingFontSize,
              color: frame.textColor,
              pointerEvents: "none",
            }}
          >
            {frame.waiting}
          </Text>
        </View>
      ) : null}

      {frame.cardTitle ? (
        <View
          style={{
            alignItems: "center",
            gap: frame.cardGap,
            paddingHorizontal: frame.cardPx,
            paddingVertical: frame.cardPy,
            borderRadius: frame.radiusLarge,
            backgroundColor: frame.panelBg,
            pointerEvents: "auto",
          }}
        >
          <Text
            style={{
              fontSize: frame.cardTitleSize,
              fontWeight: "700",
              color: frame.textColor,
            }}
          >
            {frame.cardTitle}
          </Text>
          {frame.cardMessage ? (
            <Text style={{ fontSize: frame.cardMessageSize, color: frame.secondaryColor }}>
              {frame.cardMessage}
            </Text>
          ) : null}
          {frame.cardDetail}
          {frame.actionLabel ? (
            <View
              testID="player-retry"
              accessible
              role="button"
              accessibilityLabel={frame.actionLabel}
              accessibilityState={{
                selected: frame.actionSelected,
                disabled: frame.actionDisabled,
              }}
              disabled={frame.actionDisabled}
              onPress={() => { if (!frame.actionDisabled) frame.onRetry(); }}
              style={{
                marginTop: 6,
                paddingHorizontal: 20,
                paddingVertical: 8,
                borderRadius: frame.radius,
                backgroundColor: frame.actionBg,
                borderWidth: 2,
                borderColor: frame.actionBorder,
              }}
            >
              <Text style={{ fontSize: frame.actionFontSize, color: frame.textColor }}>
                {frame.actionLabel}
              </Text>
            </View>
          ) : null}
        </View>
      ) : null}
    </View>
  );
}
