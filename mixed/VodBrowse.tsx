import { Text } from "nsh";

import type { VodBrowseText } from "./native";

// Only localized copy crosses this boundary. The surrounding controls
// and their focus, accessibility labels and callbacks belong to Rust.
export function vodBrowseText(value: VodBrowseText) {
  return (
    <Text
      testID={value.heading ? "tsx-vod-browse-heading" : "tsx-vod-browse-empty"}
      style={{
        fontFamily: value.fontFamily,
        fontSize: value.fontSize,
        color: value.color,
        numberOfLines: value.heading ? 1 : undefined,
      }}
    >
      {value.text}
    </Text>
  );
}
