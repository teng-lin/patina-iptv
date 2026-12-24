import { nativeModule } from "nsh";

import type { GameCheckFrame } from "./native";
import { presentation } from "./Presentation";

const { GameCheckPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

export async function gameCheckFrame() {
  return GameCheckPilot.frame();
}

export function GameCheck(panel: GameCheckFrame) {
  if (!panel.visible) return null;
  const { mount, revision, matchday, hint } = panel;
  const send = (answer: "later" | "yes" | "no" | "find" | "expand") =>
    GameCheckPilot.send({ mount, revision, answer });

  const collapsed = matchday && hint;
  return presentation().DefaultGameCheck({
    matchday,
    hint,
    findLabel: panel.findLabel,
    stacked: panel.stacked,
    caption: panel.caption,
    question: panel.question,
    explanation: panel.explanation,
    listing: panel.listing,
    saveNote: panel.saveNote,
    laterLabel: panel.laterLabel,
    yesLabel: panel.yesLabel,
    noLabel: panel.noLabel,
    focus: panel.focus,
    showFocus: panel.showFocus,
    width: panel.width,
    maxWidth: panel.maxWidth,
    marginRight: panel.marginRight,
    marginBottom: panel.marginBottom,
    onLater: collapsed ? undefined : () => send("later"),
    onYes: collapsed ? undefined : () => send("yes"),
    onNo: collapsed ? undefined : () => send("no"),
    onFind: !collapsed && (matchday || panel.findLabel) ? () => send("find") : undefined,
    onExpand: collapsed ? () => send("expand") : undefined,
  });
}
