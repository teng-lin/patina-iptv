import type { CatalogSources } from "./GuideServices";
import { liveView } from "./FullViews";
import { palette, screen } from "./ScreenSlot";
import { guideSlot } from "./SurfaceSlot";
import { cleanup, computed, Text, View, type Accessor } from "nsh";

import type {
  GuideHeaderCommand,
  GuideHeaderFrame,
  GuideSurface,
  RailFrame,
  RailCommand,
} from "./native";
import { PATINA_THEME } from "./settingsTheme";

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

function GuideHeaderProgram(
  read: Accessor<GuideHeaderFrame>,
  lease: GuideSurface,
  target: number,
  send: SendCommand,
) {
  let live = true;
  cleanup(() => {
    live = false;
  });
  const openMenu = () => {
    const panel = read();
    if (
      live && ownsFrame(panel, lease) && !panel.full?.active &&
      panel.programTarget === target
    ) {
      sendAction(panel, panel.openMenu, send);
    }
  };

  return (
    <View
      testID="guide-header-program"
      accessible={Boolean(read().programTitle)}
      accessibilityLabel={read().programTitle}
      accessibilityActions={
        read().openMenu > 0 && read().menuLabel
          ? [{ name: "longpress", label: read().menuLabel }]
          : []
      }
      onLongPress={openMenu}
      onContextMenu={openMenu}
      onAccessibilityAction={(e) => {
        if (e.actionName === "longpress") openMenu();
      }}
      style={{ flex: 1, minWidth: 0 }}
    >
      <Text
        style={{
          fontSize: 22,
          fontWeight: "500",
          color: "#FFFFFF",
          numberOfLines: 1,
        }}
      >
        {read().programTitle}
      </Text>
    </View>
  );
}

function GuideHeaderDetails(
  read: Accessor<GuideHeaderFrame>,
  lease: GuideSurface,
  send: SendCommand,
) {
  const accent = () => read().accentColor || PATINA_THEME.focusedCell;
  const programTarget = computed(() => read().programTarget);

  return (
    <View
      testID="guide-header-details"
      style={{ flex: 1, overflow: "hidden", gap: 4 }}
    >
      {read().gameTitle ? (
        <Text
          testID="guide-game-title"
          role="header"
          style={{
            fontSize: 16,
            color: PATINA_THEME.listText,
            flexShrink: 0,
            numberOfLines: 3,
          }}
        >
          {read().gameTitle}
        </Text>
      ) : null}

      {read().gameNotice ? (
        <Text
          testID="guide-game-notice"
          style={{
            fontSize: 16,
            color: PATINA_THEME.listText,
            flexShrink: 0,
            numberOfLines: 2,
          }}
        >
          {read().gameNotice}
        </Text>
      ) : null}

      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        <Text
          testID="guide-header-channel"
          style={{
            flex: 1,
            minWidth: 0,
            fontSize: 15,
            fontWeight: "500",
            color: PATINA_THEME.brightText,
            numberOfLines: 1,
          }}
        >
          {read().channelName}
        </Text>
        <Text
          testID="guide-header-favorite"
          style={{
            flexShrink: 0,
            fontSize: 15,
            color: accent(),
          }}
        >
          {read().favorite ? "★" : ""}
        </Text>
      </View>

      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        {() => GuideHeaderProgram(read, lease, programTarget(), send)}
        <Text
          testID="guide-header-source"
          style={{
            flexShrink: 0,
            maxWidth: "50%",
            fontSize: 15,
            color: PATINA_THEME.secondaryText,
            textAlign: "right",
            numberOfLines: 1,
          }}
        >
          {read().sourceLabel}
        </Text>
      </View>

      <View
        testID="guide-header-times"
        style={{
          flexDirection: "row",
          flexWrap: "wrap",
          alignItems: "center",
          gap: 8,
        }}
      >
        <Text
          style={{
            maxWidth: "100%",
            fontSize: 15,
            color: PATINA_THEME.brightText,
            numberOfLines: 2,
          }}
        >
          {read().timeSpan}
        </Text>
        {read().live ? (
          <View
            testID="guide-header-progress"
            style={{
              width: 72,
              height: 4,
              borderRadius: 2,
              backgroundColor: "rgba(255, 255, 255, 0.25)",
              overflow: "hidden",
            }}
          >
            <View
              style={{
                height: "100%",
                width: `${read().progressPct}%`,
                borderRadius: 2,
                backgroundColor: accent(),
              }}
            />
          </View>
        ) : null}
        <Text
          style={{
            maxWidth: "100%",
            fontSize: 15,
            color: PATINA_THEME.secondaryText,
            numberOfLines: 2,
          }}
        >
          {read().timeLeft}
        </Text>
      </View>

      {() =>
        guideSlot(read()) ?? (
          <Text
            testID="guide-header-description"
            style={{
              fontSize: 15,
              color: PATINA_THEME.secondaryText,
              numberOfLines: 4,
            }}
          >
            {read().description}
          </Text>
        )
      }
    </View>
  );
}

export function GuideRulerLabel(panel: GuideHeaderFrame, send: SendCommand) {
  if (!panel.visible) return null;

  return (
    <View
      testID="guide-ruler-label"
      style={{
        flex: 1,
        minWidth: 0,
        flexDirection: "row",
        alignItems: "center",
        gap: 6,
      }}
    >
      <Text
        testID="guide-ruler-datetime"
        style={{
          flex: 1,
          minWidth: 0,
          fontSize: 14,
          color: panel.rulerDateColor || PATINA_THEME.focusedCell,
          numberOfLines: 1,
        }}
      >
        {panel.rulerDateTime}
      </Text>
      {panel.rulerNow > 0 && panel.rulerNowLabel ? (
        <View
          testID="guide-ruler-now"
          accessible
          role="button"
          accessibilityLabel={panel.rulerNowLabel}
          onPress={() => sendAction(panel, panel.rulerNow, send)}
          style={{
            paddingHorizontal: 10,
            paddingVertical: 2,
            borderRadius: 4,
            backgroundColor: PATINA_THEME.restingBg,
          }}
        >
          <Text style={{ fontSize: 14, color: PATINA_THEME.secondaryText }}>
            {panel.rulerNowLabel}
          </Text>
        </View>
      ) : null}
    </View>
  );
}

export function GuideEmptyState(panel: GuideHeaderFrame, send: SendCommand) {
  if (!panel.visible || !panel.empty) return null;

  return (
    <View
      testID="guide-empty-state"
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
        alignItems: "center",
        justifyContent: "center",
        paddingHorizontal: 40,
        gap: 12,
        pointerEvents: panel.emptyAction > 0 ? "box-none" : "none",
      }}
    >
      <Text
        testID="guide-empty-message"
        style={{
          fontSize: 16,
          textAlign: "center",
          color: PATINA_THEME.secondaryText,
        }}
      >
        {panel.emptyMessage}
      </Text>
      {panel.emptyAction > 0 && panel.emptyActionLabel ? (
        <View
          testID={panel.emptyActionId || "guide-empty-action"}
          accessible
          role="button"
          accessibilityLabel={panel.emptyActionLabel}
          accessibilityState={{ selected: panel.emptyActionFocused }}
          onPress={() => sendAction(panel, panel.emptyAction, send)}
          style={{
            minHeight: 48,
            paddingHorizontal: 20,
            alignItems: "center",
            justifyContent: "center",
            borderRadius: 6,
            backgroundColor: panel.emptyActionFocused
              ? PATINA_THEME.focusedCell
              : PATINA_THEME.restingBg,
          }}
        >
          <Text
            style={{
              fontSize: 16,
              fontWeight: "500",
              color: panel.emptyActionFocused
                ? PATINA_THEME.focusedText
                : PATINA_THEME.listText,
            }}
          >
            {panel.emptyActionLabel}
          </Text>
        </View>
      ) : null}
    </View>
  );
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
