import { View } from "nsh";
import { presentation } from "./Presentation";
import type { DefaultSearchChoice } from "./DefaultUI";
import type { SearchChoice, SearchCommand, SearchHeaderFrame, SearchRowFrame } from "./native";

type Send = (command: SearchCommand) => void;

function bindChoice(frame: SearchHeaderFrame, choice: SearchChoice, send: Send): DefaultSearchChoice {
  const { surface, mount, revision } = frame;
  const { label, selected, focused, action } = choice;
  return { label, selected, focused, onPress: () => send({ surface, mount, revision, action }) };
}

export function SearchTitle(frame: SearchHeaderFrame) {
  return presentation().DefaultSearchTitle({ text: frame.title, fontSize: frame.titleTextSize });
}

export function SearchHint(frame: SearchHeaderFrame) {
  return presentation().DefaultSearchHint({ text: frame.hint, fontSize: frame.captionTextSize });
}

export function SearchHistoryHeading(frame: SearchHeaderFrame) {
  return presentation().DefaultSearchHistoryHeading({ text: frame.history, fontSize: frame.sectionTextSize });
}

export function SearchControls(frame: SearchHeaderFrame, send: Send) {
  if (!frame.mount || !frame.clear) return null;
  return presentation().DefaultSearchControls({
    scale: frame.scale, buttonTextSize: frame.buttonTextSize,
    clear: bindChoice(frame, frame.clear, send),
    close: frame.close ? bindChoice(frame, frame.close, send) : undefined,
  });
}

export function SearchResultsChrome(frame: SearchHeaderFrame, send: Send) {
  const { scale, buttonTextSize, captionTextSize, compact, accent, status } = frame;
  return presentation().DefaultSearchResultsChrome({
    scale, buttonTextSize, captionTextSize, compact, accent, status,
    tabs: frame.tabs.map((choice) => bindChoice(frame, choice, send)),
    filter: frame.filter ? bindChoice(frame, frame.filter, send) : undefined,
  });
}

// The native list cell around this keeps identity, press and accessibility.
export function searchRow(frame: SearchRowFrame) {
  return presentation().DefaultSearchRow(frame);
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
