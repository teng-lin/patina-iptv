import { Text, View } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

export interface DefaultSearchTextProps {
  text: string;
  fontSize: number;
}

export interface DefaultSearchButton {
  label: string;
  onPress: () => void;
}

export interface DefaultSearchChoice extends DefaultSearchButton {
  selected: boolean;
  focused: boolean;
}

export interface DefaultSearchControlsProps {
  scale: number;
  buttonTextSize: number;
  clear: DefaultSearchButton;
  close?: DefaultSearchButton;
}

export interface DefaultSearchResultsProps {
  scale: number;
  buttonTextSize: number;
  captionTextSize: number;
  compact: boolean;
  accent: string;
  status: string;
  tabs: readonly DefaultSearchChoice[];
  filter?: DefaultSearchChoice;
}

/** One result or recent search. The host resolves the colors, text sizes and
 * corner radius for the window that shows the row, and keeps its press,
 * focus and accessibility. */
export interface DefaultSearchRowProps {
  kind: string;
  title: string;
  detail: string;
  badge: string;
  scale: number;
  minHeight: number;
  inset: number;
  radius: number;
  titleSize: number;
  detailSize: number;
  badgeSize: number;
  background: string;
  titleColor: string;
  detailColor: string;
  badgeColor: string;
}

const FONT = "Roboto, sans-serif";
const CONDENSED = "'Roboto Condensed', Roboto, sans-serif";
const SECONDARY = "#FFFFFFC4";

export function DefaultSearchTitle(frame: DefaultSearchTextProps) {
  return <Text style={{
    color: PATINA_THEME.listText, fontFamily: FONT, fontSize: frame.fontSize, numberOfLines: 1,
  }}>{frame.text}</Text>;
}

export function DefaultSearchHint(frame: DefaultSearchTextProps) {
  return <Text style={{
    color: SECONDARY, fontFamily: FONT, fontSize: frame.fontSize,
  }}>{frame.text}</Text>;
}

export function DefaultSearchHistoryHeading(frame: DefaultSearchTextProps) {
  return <Text style={{
    color: SECONDARY, fontFamily: FONT, fontSize: frame.fontSize,
  }}>{frame.text}</Text>;
}

export function DefaultSearchControls(frame: DefaultSearchControlsProps) {
  const { scale, buttonTextSize } = frame;
  const button = (id: string, choice: DefaultSearchButton) => (
    <View testID={id} accessible role="button" accessibilityLabel={choice.label}
      onPress={choice.onPress}
      style={{
        minHeight: Math.round(48 * scale), maxWidth: "100%",
        paddingHorizontal: 20 * scale, alignItems: "center",
        justifyContent: "center", borderRadius: 6, backgroundColor: "#FFFFFF2C",
      }}>
      <Text style={{
        color: PATINA_THEME.listText, fontFamily: FONT,
        fontSize: buttonTextSize, fontWeight: "500", maxWidth: "100%", textAlign: "center",
      }}>{choice.label}</Text>
    </View>
  );
  return (
    <View style={{ flexDirection: "row", gap: 8 * scale }}>
      {button("tsx-search-clear", frame.clear)}
      {frame.close ? button("tsx-search-close", frame.close) : null}
    </View>
  );
}

function choiceButton(frame: DefaultSearchResultsProps, choice: DefaultSearchChoice, filter = false) {
  return (
    <View testID={filter ? "search-filter-past" : undefined}
      accessible role={filter ? "switch" : "tab"} accessibilityLabel={choice.label}
      accessibilityState={filter ? { checked: choice.selected } : { selected: choice.selected }}
      onPress={choice.onPress}
      style={{
        minHeight: Math.round(48 * frame.scale), paddingHorizontal: 18 * frame.scale,
        maxWidth: "100%", justifyContent: "center", borderRadius: 6,
        backgroundColor: choice.focused ? PATINA_THEME.focusedCell
          : choice.selected ? PATINA_THEME.restingBg : "transparent",
      }}>
      <Text style={{
        fontFamily: FONT, fontSize: frame.buttonTextSize, fontWeight: "500", numberOfLines: 1,
        color: choice.focused ? PATINA_THEME.focusedText : choice.selected ? frame.accent : SECONDARY,
      }}>{choice.label}</Text>
    </View>
  );
}

export function DefaultSearchResultsChrome(frame: DefaultSearchResultsProps) {
  const gap = 8 * frame.scale;
  return (
    <View testID="tsx-search-results" style={{ gap }}>
      <View style={{
        flexDirection: frame.compact ? "column" : "row",
        alignItems: frame.compact ? "flex-start" : "center",
        gap,
      }}>
        <View style={{ flexDirection: "row", flexWrap: "wrap", minWidth: 0, gap }}>
          {frame.tabs.map((choice) => choiceButton(frame, choice))}
        </View>
        {frame.status ? (
          <View testID="tsx-search-status" style={{ flex: frame.compact ? undefined : 1, minWidth: 0 }}>
            <Text style={{
              color: SECONDARY, fontFamily: FONT,
              fontSize: frame.captionTextSize, numberOfLines: frame.compact ? 2 : 1,
            }}>{frame.status}</Text>
          </View>
        ) : null}
      </View>
      {frame.filter ? (
        <View style={{ flexDirection: "row", flexWrap: "wrap" }}>
          {choiceButton(frame, frame.filter, true)}
        </View>
      ) : null}
    </View>
  );
}

export function DefaultSearchRow(row: DefaultSearchRowProps) {
  // Sports titles wrap, so their rows grow. The rest keep one line each and
  // reserve the badge's gap, so titles in one list end at the same edge.
  const lines = row.kind === "sports" ? 2 : 1;
  return (
    <View testID="tsx-search-row" style={{
      width: "100%", minHeight: row.minHeight, paddingHorizontal: row.inset,
      flexDirection: "row", alignItems: "center", gap: 16,
      borderRadius: row.radius, backgroundColor: row.background,
    }}>
      <View style={{ flex: 1, minWidth: 0 }}>
        <Text style={{
          color: row.titleColor, fontFamily: row.kind === "program" ? CONDENSED : FONT,
          fontSize: row.titleSize, numberOfLines: lines,
        }}>{row.title}</Text>
        {row.kind === "history" ? null : (
          <Text style={{
            color: row.detailColor, fontFamily: FONT,
            fontSize: row.detailSize, numberOfLines: lines,
          }}>{row.detail}</Text>
        )}
      </View>
      {row.kind === "sports" || row.kind === "history" ? null : (
        <Text style={{ color: row.badgeColor, fontFamily: FONT, fontSize: row.badgeSize }}>{row.badge}</Text>
      )}
    </View>
  );
}
