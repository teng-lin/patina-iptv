import { mount, signal, Text, View } from "nsh";
import {
  DefaultSearchControls, DefaultSearchHint, DefaultSearchHistoryHeading,
  DefaultSearchResultsChrome, DefaultSearchTitle,
} from "patina-sdk";

function Preview() {
  const log = signal("Pressed");
  const button = (label: string) => ({ label, onPress: () => log.set(log() + " " + label) });
  const sizes = { scale: 1, buttonTextSize: 16, captionTextSize: 14, accent: "#00CCFF" };
  return (
    <View>
      {DefaultSearchTitle({ text: "Find", fontSize: 26, close: button("Close") })}
      {DefaultSearchTitle({ text: "Plain", fontSize: 26 })}
      {DefaultSearchHint({ text: "Enter words", fontSize: 14 })}
      {DefaultSearchHistoryHeading({ text: "Recent", fontSize: 18 })}
      <View testID="wide">
        {DefaultSearchControls({ ...sizes, clear: button("Clear") })}
        {DefaultSearchResultsChrome({
          ...sizes, compact: false, status: "Two matches",
          tabs: [
            { ...button("River"), focused: false, selected: true },
            { ...button("Hill"), focused: true, selected: false },
          ],
          filter: { ...button("Past"), focused: false, selected: true },
        })}
      </View>
      <View testID="compact">
        {DefaultSearchControls({ ...sizes, clear: button("Erase") })}
        {DefaultSearchResultsChrome({ ...sizes, compact: true, status: "", tabs: [
          { ...button("Lake"), focused: false, selected: false },
        ] })}
      </View>
      <Text>{log()}</Text>
    </View>
  );
}
mount(Preview);
