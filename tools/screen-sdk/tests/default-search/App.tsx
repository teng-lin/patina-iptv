import { mount, signal, Text, View } from "nsh";
import {
  DefaultSearchControls, DefaultSearchHint, DefaultSearchHistoryHeading,
  DefaultSearchResultsChrome, DefaultSearchRow, DefaultSearchTitle,
} from "patina-sdk";

const row = {
  scale: 1, minHeight: 52, inset: 14, radius: 6, titleSize: 20, detailSize: 16, badgeSize: 15,
  background: "#FFFFFF00", titleColor: "#E8EDF0FF", detailColor: "#FFFFFFC4", badgeColor: "#F2CE8CFF",
};
const rows = [
  { ...row, kind: "program", title: "Harbor News", detail: "Pier 9 · 18:00", badge: "On now" },
  { ...row, kind: "channel", title: "Pier 9", detail: "Channel", badge: "", radius: 14,
    background: "#C8DDEBFF", titleColor: "#171C20FF", detailColor: "#171C20C4" },
  { ...row, kind: "history", title: "harbor", detail: "", badge: "" },
  { ...row, kind: "sports", title: "River Town at Hill City", detail: "Tonight", badge: "" },
  { ...row, kind: "sports", id: "long-sports", detail: "Tonight", badge: "",
    title: "River Town Rowing and Athletic Club at Hill City Harbor Wanderers and Friends" },
  { ...row, kind: "movie", title: "Quiet Harbor", detail: "2019", badge: "7.4" },
];

function Preview() {
  const log = signal("Pressed");
  const button = (label: string) => ({ label, onPress: () => log.set(log() + " " + label) });
  const sizes = { scale: 1, buttonTextSize: 16, captionTextSize: 14, accent: "#00CCFF" };
  return (
    <View>
      {DefaultSearchTitle({ text: "Find", fontSize: 26 })}
      {DefaultSearchHint({ text: "Enter words", fontSize: 14 })}
      {DefaultSearchHistoryHeading({ text: "Recent", fontSize: 18 })}
      <View testID="wide">
        {DefaultSearchControls({ ...sizes, clear: button("Clear"), close: button("Close") })}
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
      <View testID="rows" style={{ width: 400 }}>
        {rows.map((row) => <View testID={"row-" + ("id" in row ? row.id : row.kind)}>{DefaultSearchRow(row)}</View>)}
      </View>
      <Text>{log()}</Text>
    </View>
  );
}
mount(Preview);
