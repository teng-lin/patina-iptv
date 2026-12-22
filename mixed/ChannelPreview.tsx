import { Text, View } from "nsh";
import type { ChannelPreviewFrame } from "./native";

// Both Rust preview shells supply only already-localized, privacy-filtered copy.
export function channelPreviewChrome(frame: ChannelPreviewFrame) {
  const family = frame.swipe ? undefined : frame.fontFamily;
  const lines = frame.swipe ? 1 : undefined;
  return (
    <View testID="tsx-channel-preview" style={{ gap: frame.swipe ? 4 : 6, pointerEvents: "none" }}>
      <Text
        testID={frame.swipe ? "swipe-preview-channel" : "channel-preview-channel"}
        style={{ fontFamily: family, fontSize: frame.channelSize, color: frame.secondaryColor,
          fontWeight: frame.swipe ? "bold" : undefined, numberOfLines: lines }}
      >
        {frame.channel}
      </Text>
      <Text style={{ fontFamily: family, fontSize: frame.titleSize, color: frame.textColor,
        fontWeight: frame.swipe ? undefined : "500", numberOfLines: lines }}>
        {frame.title}
      </Text>
      {!frame.swipe && (
        <Text style={{ fontFamily: family, fontSize: frame.channelSize, color: frame.textColor }}>
          {frame.times}
        </Text>
      )}
    </View>
  );
}
