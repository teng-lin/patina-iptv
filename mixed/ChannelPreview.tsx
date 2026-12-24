import type { ChannelPreviewFrame } from "./native";
import { presentation } from "./Presentation";

// Both Rust preview shells supply only already-localized, privacy-filtered copy.
export function channelPreviewChrome(frame: ChannelPreviewFrame) {
  const { channel, title, times, swipe, channelSize, titleSize, textColor, secondaryColor, fontFamily } = frame;
  return presentation().DefaultChannelPreview({
    channel, title, times, swipe, channelSize, titleSize, textColor, secondaryColor, fontFamily,
  });
}
