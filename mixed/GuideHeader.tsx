import type { CatalogSources } from "./GuideServices";
import { liveView } from "./FullViews";
import { palette, screen } from "./ScreenSlot";
import { guideSlot } from "./SurfaceSlot";
import { cleanup, computed, View, type Accessor } from "nsh";

import type {
  GuideHeaderCommand,
  GuideHeaderFrame,
  GuideSurface,
  RailFrame,
  RailCommand,
} from "./native";
import { presentation } from "./Presentation";

type SendCommand = (command: GuideHeaderCommand) => void;

function sendAction(
  panel: GuideHeaderFrame,
  action: number,
  send: SendCommand,
) {
  if (!action) return;
  send({
    surface: panel.surface,
    mount: panel.mount,
    version: panel.version,
    action,
  });
}

function ownsFrame(panel: GuideHeaderFrame, lease: GuideSurface) {
  return (
    panel.visible &&
    panel.surface === lease.surface &&
    panel.mount === lease.mount
  );
}

// The native shell sets the stock header and grid aside under a full guide.
// Keep their layout hosts, but retire the hidden children and press targets.
function stockChrome(read: Accessor<GuideHeaderFrame>, lease: GuideSurface) {
  return computed(() => {
    const panel = read();
    return ownsFrame(panel, lease) && !panel.full?.active;
  });
}

function bindProgramMenu(
  read: Accessor<GuideHeaderFrame>,
  lease: GuideSurface,
  target: number,
  send: SendCommand,
) {
  let live = true;
  cleanup(() => {
    live = false;
  });
  return () => {
    const panel = read();
    if (
      live && ownsFrame(panel, lease) && !panel.full?.active &&
      panel.programTarget === target
    ) {
      sendAction(panel, panel.openMenu, send);
    }
  };
}

function GuideHeaderDetails(
  read: Accessor<GuideHeaderFrame>,
  lease: GuideSurface,
  send: SendCommand,
) {
  const programTarget = computed(() => read().programTarget);
  return presentation().DefaultGuideHeader({
    accentColor: () => read().accentColor,
    gameTitle: () => read().gameTitle,
    gameNotice: () => read().gameNotice,
    channelName: () => read().channelName,
    favorite: () => read().favorite,
    programTitle: () => read().programTitle,
    sourceLabel: () => read().sourceLabel,
    timeSpan: () => read().timeSpan,
    timeLeft: () => read().timeLeft,
    live: () => read().live,
    progressPct: () => read().progressPct,
    description: () => read().description,
    menuLabel: () => read().openMenu > 0 ? read().menuLabel : "",
    bindMenu: () => bindProgramMenu(read, lease, programTarget(), send),
    slot: () => guideSlot(read()),
  });
}

export function GuideRulerLabel(panel: GuideHeaderFrame, send: SendCommand) {
  if (!panel.visible) return null;
  return presentation().DefaultGuideRuler({
    dateTime: panel.rulerDateTime,
    dateColor: panel.rulerDateColor,
    nowLabel: panel.rulerNowLabel,
    onNow: panel.rulerNow > 0 ? () => sendAction(panel, panel.rulerNow, send) : undefined,
  });
}

export function GuideEmptyState(panel: GuideHeaderFrame, send: SendCommand) {
  if (!panel.visible || !panel.empty) return null;
  return presentation().DefaultGuideEmpty({
    message: panel.emptyMessage,
    actionId: panel.emptyActionId,
    actionLabel: panel.emptyActionLabel,
    actionFocused: panel.emptyActionFocused,
    onAction: panel.emptyAction > 0 ? () => sendAction(panel, panel.emptyAction, send) : undefined,
  });
}

export function guideHeaderRenderers(
  frames: readonly Accessor<GuideHeaderFrame>[],
  send: SendCommand,
  rails?: readonly Accessor<RailFrame>[],
  press?: (command: RailCommand) => void,
  services?: CatalogSources,
) {
  return {
    header: (lease: GuideSurface) => {
      const read = frames[lease.surface];
      if (!read) return null;
      // Within the stock lease, keep paint updates separate from press identity.
      const mounted = stockChrome(read, lease);
      return (
        <View
          testID="tsx-guide-header-details"
          style={{ flex: 1, minHeight: 0, overflow: "hidden" }}
        >
          {() => (mounted() ? GuideHeaderDetails(read, lease, send) : null)}
        </View>
      );
    },
    lineup: (lease: GuideSurface) => {
      const read = frames[lease.surface];
      if (!read) return null;
      // Share one lease check across the projection, services and all logos.
      // Only entering or leaving full view should remount the slot.
      const active = computed(() => {
        const f = read();
        return ownsFrame(f, lease) && f.full?.active ? f : undefined;
      });
      const full = computed(() => !!active());
      return (
        <View
          testID="tsx-guide-lineup"
          style={{
            flex: 1,
            minHeight: 0,
            pointerEvents: full() ? "box-none" : "none",
          }}
        >
          {() => {
            if (full())
              return liveView(
                active,
                (f, action) => sendAction(f, action, send),
                rails?.[lease.surface],
                press,
                lease.surface === 0 ? services : undefined,
              );
            const f = read();
            if (!ownsFrame(f, lease) || !f.lineup?.length) return null;
            return screen("guide", (draw) =>
              draw(
                Object.freeze({
                  kind: "guide",
                  keys: f.lineupKeys,
                  theme: Object.freeze({
                    ...palette,
                    accent: f.accentColor || palette.accent,
                  }),
                  time: f.lineupTime,
                  rows: Object.freeze(
                    f.lineup.map(
                      ({
                        channel,
                        title,
                        timeSpan,
                        state,
                        live,
                        focused,
                        next,
                      }) =>
                        Object.freeze({
                          channel,
                          title,
                          timeSpan,
                          state,
                          live,
                          focused,
                          next: Object.freeze({
                            title: next.title,
                            timeSpan: next.timeSpan,
                          }),
                        }),
                    ),
                  ),
                  next: Object.freeze({
                    title: f.lineupNext.title,
                    timeSpan: f.lineupNext.timeSpan,
                  }),
                }),
              ),
            );
          }}
        </View>
      );
    },
    ruler: (lease: GuideSurface) => {
      const read = frames[lease.surface];
      if (!read) return null;
      const mounted = stockChrome(read, lease);
      return (
        <View
          testID="tsx-guide-ruler-label"
          style={{
            flex: 1,
            minWidth: 0,
            flexDirection: "row",
            alignItems: "center",
          }}
        >
          {() => (mounted() ? GuideRulerLabel(read(), send) : null)}
        </View>
      );
    },
    empty: (lease: GuideSurface) => {
      const read = frames[lease.surface];
      if (!read) return null;
      const mounted = stockChrome(read, lease);
      return (
        <View
          testID="tsx-guide-empty-state"
          style={{
            position: "absolute",
            top: 0,
            right: 0,
            bottom: 0,
            left: 0,
            pointerEvents: "box-none",
          }}
        >
          {() => (mounted() ? GuideEmptyState(read(), send) : null)}
        </View>
      );
    },
  };
}
