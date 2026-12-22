import { Text, View } from "nsh";
import type { SearchChoice, SearchCommand, SearchHeaderFrame } from "./native";
import { PATINA_THEME } from "./settingsTheme";

type Send = (command: SearchCommand) => void;
const FONT = "Roboto, sans-serif";
const SECONDARY = "#FFFFFFC4";

function press(frame: SearchHeaderFrame, choice: SearchChoice, send: Send) {
  const { surface, mount, revision } = frame;
  return () => send({ surface, mount, revision, action: choice.action });
}

export function SearchTitle(frame: SearchHeaderFrame) {
  return <Text style={{
    color: PATINA_THEME.listText, fontFamily: FONT, fontSize: frame.titleTextSize, numberOfLines: 1,
  }}>{frame.title}</Text>;
}

export function SearchHint(frame: SearchHeaderFrame) {
  return <Text style={{
    color: SECONDARY, fontFamily: FONT, fontSize: frame.captionTextSize,
  }}>{frame.hint}</Text>;
}

export function SearchHistoryHeading(frame: SearchHeaderFrame) {
  return <Text style={{
    color: SECONDARY, fontFamily: FONT, fontSize: frame.sectionTextSize,
  }}>{frame.history}</Text>;
}

export function SearchControls(frame: SearchHeaderFrame, send: Send) {
  const { scale, buttonTextSize } = frame;
  const button = (id: string, choice: SearchChoice) => (
    <View testID={id} accessible role="button" accessibilityLabel={choice.label}
      onPress={press(frame, choice, send)}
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
  if (!frame.mount || !frame.clear) return null;
  return (
    <View style={{ flexDirection: "row", gap: 8 * scale }}>
      {button("tsx-search-clear", frame.clear)}
      {frame.close ? button("tsx-search-close", frame.close) : null}
    </View>
  );
}

function choiceButton(frame: SearchHeaderFrame, choice: SearchChoice, send: Send, filter = false) {
  return (
    <View testID={filter ? "search-filter-past" : undefined}
      accessible role={filter ? "switch" : "tab"} accessibilityLabel={choice.label}
      accessibilityState={filter ? { checked: choice.selected } : { selected: choice.selected }}
      onPress={press(frame, choice, send)}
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

export function SearchResultsChrome(frame: SearchHeaderFrame, send: Send) {
  const gap = 8 * frame.scale;
  return (
    <View testID="tsx-search-results" style={{ gap }}>
      <View style={{
        flexDirection: frame.compact ? "column" : "row",
        alignItems: frame.compact ? "flex-start" : "center",
        gap,
      }}>
        <View style={{ flexDirection: "row", flexWrap: "wrap", minWidth: 0, gap }}>
          {frame.tabs.map((choice) => choiceButton(frame, choice, send))}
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
          {choiceButton(frame, frame.filter, send, true)}
        </View>
      ) : null}
    </View>
  );
}

export function searchChromeRenderers(send: Send) {
  return {
    title: (frame: SearchHeaderFrame) => <View testID="tsx-search-title">{SearchTitle(frame)}</View>,
    controls: (frame: SearchHeaderFrame) => <View>{SearchControls(frame, send)}</View>,
    hint: (frame: SearchHeaderFrame) => <View testID="tsx-search-hint">{SearchHint(frame)}</View>,
    history: (frame: SearchHeaderFrame) => <View testID="tsx-search-history">{SearchHistoryHeading(frame)}</View>,
    results: (frame: SearchHeaderFrame) => <View>{SearchResultsChrome(frame, send)}</View>,
  };
}
