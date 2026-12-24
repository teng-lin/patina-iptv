import { Text, View } from "nsh";

export interface DefaultChannelPreviewProps {
  channel: string;
  title: string;
  times: string;
  swipe: boolean;
  channelSize: number;
  titleSize: number;
  textColor: string;
  secondaryColor: string;
  fontFamily: string;
}

/** Passive channel and programme labels for list and swipe previews. */
export function DefaultChannelPreview(props: DefaultChannelPreviewProps) {
  const family = props.swipe ? undefined : props.fontFamily;
  const lines = props.swipe ? 1 : undefined;
  return (
    <View testID="tsx-channel-preview" style={{ gap: props.swipe ? 4 : 6, pointerEvents: "none" }}>
      <Text
        testID={props.swipe ? "swipe-preview-channel" : "channel-preview-channel"}
        style={{ fontFamily: family, fontSize: props.channelSize, color: props.secondaryColor,
          fontWeight: props.swipe ? "bold" : undefined, numberOfLines: lines }}
      >
        {props.channel}
      </Text>
      <Text style={{ fontFamily: family, fontSize: props.titleSize, color: props.textColor,
        fontWeight: props.swipe ? undefined : "500", numberOfLines: lines }}>
        {props.title}
      </Text>
      {!props.swipe && (
        <Text style={{ fontFamily: family, fontSize: props.channelSize, color: props.textColor }}>
          {props.times}
        </Text>
      )}
    </View>
  );
}
