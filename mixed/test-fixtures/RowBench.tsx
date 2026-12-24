// Benchmark only (see mixed/row_bench.py). TSX paint for the rows of two
// native virtualized lists. The lists keep identity, input and accessibility.
import { nativeModule, Text, View, type JSX } from "nsh";
import type { ChannelRowFrame } from "../native";

export interface GuideRowFrame {
  top: number;
  height: number;
  radius: number;
  inset: number;
  fontSize: number;
  cells: { left: number; width: number; title: string; fill: string; ink: string; opacity: number }[];
}

export const { GuideRowBench } = nativeModule<{
  GuideRowBench: (props: { renderRow?: (row: GuideRowFrame) => JSX.Element }) => JSX.Element;
}>("patina/row-bench");

const sans = "Roboto, sans-serif";
const condensed = "'Roboto Condensed', Roboto, sans-serif";
const fill = { position: "absolute", left: 0, right: 0, top: 0, bottom: 0 } as const;

export function guideRow(row: GuideRowFrame) {
  return (
    <View style={{ ...fill, pointerEvents: "none" }}>
      {row.cells.map((cell) => (
        <View testID="slot-program" style={{ position: "absolute", left: cell.left, width: cell.width,
          top: row.top, height: row.height, borderRadius: row.radius, paddingHorizontal: row.inset,
          justifyContent: "center", overflow: "hidden", backgroundColor: cell.fill, opacity: cell.opacity }}>
          <Text style={{ fontFamily: condensed, fontSize: row.fontSize, color: cell.ink,
            numberOfLines: 1, textOverflow: "ellipsis" }}>{cell.title}</Text>
        </View>
      ))}
    </View>
  );
}

export function listRow(row: ChannelRowFrame) {
  if (row.part.endsWith("-panel")) {
    return <View style={{ ...fill, backgroundColor: row.overlay ? "#101418E6" : "#101418" }} />;
  }
  if (row.part !== "channel" && row.part !== "group") {
    return (
      <Text style={{ fontFamily: sans, fontSize: row.headingSize, color: "#FFFFFFC4", numberOfLines: 1,
        paddingHorizontal: row.leading, paddingVertical: 10 }}>{row.heading}</Text>
    );
  }
  return (
    <View style={{ ...fill, justifyContent: "center", borderRadius: 6, paddingLeft: row.leading,
      paddingRight: row.trailing,
      backgroundColor: row.focused ? "#C8DDEB" : row.current ? "#FFFFFF16" : "#FFFFFF00" }}>
      <Text style={{ fontFamily: sans, fontSize: row.headingSize, numberOfLines: 1,
        color: row.focused ? "#171C20" : "#E8EDF0" }}>{row.heading}</Text>
      {row.part === "channel" && <Text style={{ fontFamily: condensed, fontSize: row.detailSize, numberOfLines: 1,
        color: row.focused ? "#171C20C4" : "#FFFFFFC4" }}>{row.detail}</Text>}
    </View>
  );
}
