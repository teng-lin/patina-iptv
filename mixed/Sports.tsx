import { nativeModule, View, type ScrollRef } from "nsh";

import { liveSender } from "./slotCommands";
import { stadium } from "./SpotlightArt";
import { sportsSlot } from "./SportsSlot";
import { ConfirmationBody } from "./Confirmation";
import { presentation } from "./Presentation";
import { guideRail, sectionRail } from "./ScreenSlot";
import { type DefaultSportsItem, type DefaultSportsRailItem } from "./DefaultUI";
import type { SportsFrame } from "./native";

const { SportsPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

function sendSports(panel: SportsFrame, action: number) {
  SportsPilot.send({
    surface: panel.surface,
    mount: panel.mount,
    version: panel.version,
    action,
  });
}

// Capture the native stamp once. A renderer may retain a callback after cleanup.
function sportsSender({ surface, mount, version, visible }: SportsFrame) {
  return liveSender(
    (action) => SportsPilot.send({ surface, mount, version, action }),
    () => visible,
  );
}

export function sportsChrome(frame: SportsFrame) {
  const panel = withSectionRail(frame);
  if (panel.spotlight) {
    // Bind both slots here so a retained layout cannot renew their commands.
    const send = sportsSender(panel);
    const sports = sportsSlot(
      panel,
      send,
      () => sportsPreviewChrome(panel),
      () => sectionRailChrome(panel),
    );
    const { expanded, visible, width } = panel.rail;
    return presentation().DefaultSpotlight({
      sports,
      expandedRail: !panel.spotlight.matchday && expanded && visible
        ? { width, navigation: sectionRailChrome(panel) }
        : undefined,
    });
  }
  if (panel.bodyStyle) {
    const { visible, emptyMessage, nextSchedule: next } = panel;
    const { scale, titleSize, controlSize, controlHeight, fontFamily,
      controlBackground, controlColor } = panel.bodyStyle;
    const action = next?.action;
    const send = sportsSender(panel);
    return presentation().DefaultSportsBody({
      visible,
      emptyMessage,
      nextSchedule: next && { label: next.label, selected: next.selected },
      bodyStyle: { scale, titleSize, controlSize, controlHeight, fontFamily,
        controlBackground, controlColor },
    }, () => {
      if (action) send(action);
    });
  }

  if (panel.dialog) {
    return ConfirmationBody(
      panel.dialog,
      (index) => sendSports(panel, index + 1),
      {
        titleID: panel.dialogWatch ? "sports-details-title" : undefined,
        titleLines: panel.dialogWatch ? 4 : 2,
        bodyLines: 2,
        actionRowID: panel.dialogWatch ? "sports-start-over" : undefined,
        separateLast: panel.dialogWatch,
        focusable: true,
        regularButtons: true,
        buttonLines: 1,
      },
    );
  }
  return (
    <View testID="tsx-sports" style={{ flex: 1 }}>
      {Sports(panel)}
    </View>
  );
}

export function sportsPreviewChrome(panel: SportsFrame) {
  if (!panel.visible || panel.agenda) return null;
  const { visible, agenda } = panel;
  const {
    width, height, playing, canOpen, openLabel, openAction, idleLabel, idleBackground,
    caption, captionFontFamily, captionFontSize, captionPadX, captionPadY,
    backShown, backLabel, backAction, backBackground, backIcon, backLeft, backTop, backSize,
  } = panel.preview;
  const send = sportsSender(panel);
  return presentation().DefaultSportsPreview(
    {
      visible, agenda,
      preview: {
        width, height, playing, canOpen, openLabel, idleLabel, idleBackground,
        caption, captionFontFamily, captionFontSize, captionPadX, captionPadY,
        backShown, backLabel, backBackground, backIcon, backLeft, backTop, backSize,
      },
    },
    canOpen && openAction ? () => send(openAction) : undefined,
    backShown && backAction ? () => send(backAction) : undefined,
    panel.spotlight?.matchday ? stadium : undefined,
  );
}

// Only the exact public row offered by this render can select its bound action.
function bindRows<T extends object>(send: (action: number) => void) {
  const actions = new Map<T, number>();
  return {
    bind(item: T, action: number) {
      if (action) actions.set(item, action);
    },
    press(item: T) {
      const action = actions.get(item);
      if (action) send(action);
    },
  };
}

// A new frame draws the rail again: keep where each window's list was.
const railOffsets = new Map<number, number>();

const SECTION_RAIL = 76;

// A guide's rail stays slim. `expanded` then only means that it has the focus.
function withSectionRail(panel: SportsFrame): SportsFrame {
  return guideRail() ? { ...panel, rail: { ...panel.rail, width: SECTION_RAIL } } : panel;
}

/** The installed guide's rail, or null for Patina's own. */
function drawnRail(panel: SportsFrame) {
  const { visible, agenda, rail } = panel;
  if (!visible || agenda || !rail.visible) return null;
  const send = sportsSender(panel);
  return sectionRail(Object.freeze({
    width: SECTION_RAIL,
    items: Object.freeze(rail.rows.map(({ label, icon, selected, focused, bottom, action }) =>
      Object.freeze({ label, icon, selected, focused, bottom, run: () => send(action) }))),
  }));
}

function sectionRailChrome(panel: SportsFrame) {
  const drawn = drawnRail(panel);
  return drawn ? <View testID="sports-section-rail" style={{ width: SECTION_RAIL, flex: 1, flexShrink: 0, flexDirection: "row" }}>{drawn}</View> : sportsRailChrome(panel);
}

// Also the Classic layout's own slot, whose width is native: always Patina's rail.
export function sportsRailChrome(panel: SportsFrame) {
  const { surface, visible, agenda, rail } = panel;
  const { expanded, scrolls, width, background, gap, margin, padding, radius,
    iconSize, textSize, fontFamily } = rail;
  const select = bindRows<DefaultSportsRailItem>(sportsSender(panel));
  const rows = rail.rows.map(({ action, label, icon, bottom, selected,
    color, background, height, sideMargin }) => {
    const item = { label, icon, bottom, selected, color, background, height, sideMargin };
    if (!agenda && rail.visible) select.bind(item, action);
    return item;
  });
  return presentation().DefaultSportsRail({
    visible, agenda,
    rail: { visible: rail.visible, expanded, scrolls, width, background, gap, margin,
      padding, radius, iconSize, textSize, fontFamily, rows },
  }, select.press, {
    ref: (node: ScrollRef | null) => {
      const y = railOffsets.get(surface) ?? 0;
      if (node && y > 0) node.scrollTo({ y, animated: false });
    },
    onScroll: (y) => { railOffsets.set(surface, y); },
  });
}

export function Sports(panel: SportsFrame) {
  const { visible, agenda, title, league, focusedTitle, eventTime,
    watchState, okHint, fixtureStatus } = panel;
  const send = sportsSender(panel);
  const select = bindRows<DefaultSportsItem>(send);
  const details = bindRows<DefaultSportsItem>(send);
  function project(rows: SportsFrame["groups"], group: boolean) {
    return rows.map(({ id, title, active, isSwitch, checked, action, detailsAction }) => {
      const item = { id, title, active, isSwitch, checked };
      select.bind(item, action);
      if (group) details.bind(item, detailsAction);
      return item;
    });
  }
  return presentation().DefaultSports(
    {
      visible, agenda, title, league, focusedTitle, eventTime, watchState, okHint, fixtureStatus,
      groups: project(panel.groups, true),
      controls: project(panel.controls, false),
    },
    select.press,
    details.press,
  );
}
