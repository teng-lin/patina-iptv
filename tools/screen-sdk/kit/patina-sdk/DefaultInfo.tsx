import { Text, View } from "nsh";

export interface DefaultInfoProps {
  detailSize: number;
  titleSize: number;
  badgeSize: number;
  header?: {
    channel: string;
    channelLines: number;
    title: string;
    titleLines: number;
    game?: string | null;
    kickoff?: string | null;
    badges: readonly string[];
    showBadges: boolean;
  } | null;
  footer?: {
    next?: string | null;
    rates?: string | null;
  } | null;
}

const white = "#ffffff";
const secondary = "#ffffffc4";

export function DefaultInfo(props: DefaultInfoProps) {
  const detail = { fontSize: props.detailSize, color: secondary };
  const header = props.header;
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
                fontSize: props.badgeSize,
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
            fontSize: props.titleSize,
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

  const footer = props.footer;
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
