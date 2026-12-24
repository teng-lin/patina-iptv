import { nativeModule, View } from "nsh";

import { stadium } from "./SpotlightArt";
import { sportsSlot } from "./SportsSlot";
import { ConfirmationBody } from "./Confirmation";
import {
  DefaultSports,
  DefaultSportsBody,
  DefaultSportsPreview,
  DefaultSportsRail,
} from "./DefaultUI";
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

export function sportsChrome(panel: SportsFrame) {
  if (panel.spotlight) {
    return (
      <View style={{ flex: 1 }}>
        {sportsSlot(
          panel,
          (action) => sendSports(panel, action),
          () => sportsPreviewChrome(panel),
          () => sportsRailChrome(panel),
        )}
        {!panel.spotlight.matchday &&
        panel.rail.expanded &&
        panel.rail.visible ? (
          <View
            style={{
              position: "absolute",
              top: 0,
              bottom: 0,
              left: 0,
              width: panel.rail.width,
            }}
          >
            {sportsRailChrome(panel)}
          </View>
        ) : null}
      </View>
    );
  }
  if (panel.bodyStyle) {
    const next = panel.nextSchedule;
    return DefaultSportsBody(panel, () => {
      if (next) sendSports(panel, next.action);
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
  const p = panel.preview;
  return DefaultSportsPreview(
    panel,
    p.canOpen && p.openAction ? () => sendSports(panel, p.openAction) : undefined,
    p.backShown && p.backAction ? () => sendSports(panel, p.backAction) : undefined,
    panel.spotlight?.matchday ? stadium : undefined,
  );
}

export function sportsRailChrome(panel: SportsFrame) {
  return DefaultSportsRail(panel, (item) => sendSports(panel, item.action));
}

export function Sports(panel: SportsFrame) {
  return DefaultSports(
    panel,
    (item) => sendSports(panel, item.action),
    (item) => sendSports(panel, item.detailsAction),
  );
}
