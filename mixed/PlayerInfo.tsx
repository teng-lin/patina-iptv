import { Text, View } from "nsh";
import type { PlayerInfoFrame } from "./native";

const white = "#ffffff";
const secondary = "#ffffffc4";

export function playerInfoChrome(frame: PlayerInfoFrame) {
  const detail = { fontSize: frame.detailSize, color: secondary };
  const header = frame.header;
  if (header) {
    return (
      <View testID="tsx-player-info-header" style={{ gap: 5 }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
          <Text
            testID="player-card-channel"
            style={{ ...detail, flex: 1, minWidth: 0, numberOfLines: header.channelLines }}
          >
            {header.channel}
          </Text>
          {header.badges.map((badge, index) => (
            <Text
              testID={`player-info-badge-${index}`}
              accessibilityElementsHidden={!header.showBadges || !badge}
              style={{
                paddingHorizontal: badge ? 6 : 0,
                paddingVertical: 1,
                borderRadius: 4,
                backgroundColor: badge ? "#ffffff42" : "transparent",
                color: white,
                fontSize: frame.badgeSize,
                fontWeight: "bold",
                opacity: header.showBadges ? 1 : 0,
              }}
            >
              {badge}
            </Text>
          ))}
        </View>
        <Text
          testID="player-card-title"
          style={{
            fontSize: frame.titleSize,
            fontWeight: "bold",
            color: white,
            numberOfLines: header.titleLines,
          }}
        >
          {header.title}
        </Text>
        {header.game != null ? (
          <Text testID="player-card-game" style={{ ...detail, color: white, numberOfLines: 1 }}>
            {header.game}
          </Text>
        ) : null}
        {header.kickoff != null ? (
          <Text testID="player-card-kickoff" style={{ ...detail, numberOfLines: 1 }}>
            {header.kickoff}
          </Text>
        ) : null}
      </View>
    );
  }

  const footer = frame.footer;
  if (!footer) return null;
  return (
    <View testID="tsx-player-info-footer" style={{ gap: 5 }}>
      {footer.next != null ? (
        <Text testID="player-card-next" role="text" style={{ ...detail, numberOfLines: 1 }}>
          {footer.next}
        </Text>
      ) : null}
      {footer.rates != null ? (
        <Text testID="player-rates" style={{ ...detail, numberOfLines: 1 }}>
          {footer.rates}
        </Text>
      ) : null}
    </View>
  );
}
