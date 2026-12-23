import { Image, nativeModule, Scroll, Text, View } from "nsh";

import { stadium } from "./SpotlightArt";
import { sportsSlot } from "./SportsSlot";
import { ConfirmationBody } from "./Confirmation";
import type { SportsFrame, SportsItem, SportsRailItem } from "./native";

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
  if (panel.bodyStyle) return sportsBody(panel);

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

function sportsBody(panel: SportsFrame) {
  const style = panel.bodyStyle;
  if (!style || !panel.visible) return null;
  const next = panel.nextSchedule;
  return (
    <View testID="tsx-sports-body" style={{ flexShrink: 0 }}>
      {next ? (
        <View
          testID="sports-next-schedule"
          accessible
          focusable
          role="button"
          accessibilityLabel={next.label}
          accessibilityState={{ selected: next.selected }}
          onPress={() => sendSports(panel, next.action)}
          style={{
            minHeight: style.controlHeight,
            paddingHorizontal: 12 * style.scale,
            paddingVertical: 4 * style.scale,
            justifyContent: "center",
            borderRadius: 6,
            backgroundColor: style.controlBackground,
          }}
        >
          <Text
            style={{
              fontFamily: style.fontFamily,
              fontSize: style.controlSize,
              color: style.controlColor,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
          >
            {next.label}
          </Text>
        </View>
      ) : null}
      {panel.emptyMessage ? (
        <View
          testID="sports-empty"
          style={{ padding: 24 * style.scale, alignItems: "flex-start" }}
        >
          <Text
            style={{
              fontFamily: style.fontFamily,
              fontSize: style.titleSize,
              fontWeight: "500",
              color: "#F5F3EE",
              numberOfLines: 2,
            }}
          >
            {panel.emptyMessage}
          </Text>
        </View>
      ) : null}
    </View>
  );
}

export function sportsPreviewChrome(panel: SportsFrame) {
  if (!panel.visible || panel.agenda) return null;
  const p = panel.preview;
  const send = (action: number) => sendSports(panel, action);
  return (
    <View testID="tsx-sports-preview" style={{ flexShrink: 0 }}>
      <View
        testID="sports-preview"
        accessible
        role="button"
        accessibilityLabel={p.openLabel}
        accessibilityState={{ disabled: !p.canOpen }}
        onPress={
          p.canOpen && p.openAction ? () => send(p.openAction) : undefined
        }
        style={{
          width: p.width,
          height: p.height,
          overflow: "hidden",
          borderRadius: 10,
          alignItems: "center",
          justifyContent: "center",
          backgroundColor: p.playing ? "#00000000" : p.idleBackground,
        }}
      >
        {!p.playing && panel.spotlight?.matchday && stadium ? (
          <Image
            accessible={false}
            src={stadium}
            style={{ width: p.width, height: p.height, objectFit: "cover" }}
          />
        ) : !p.playing ? (
          <Text
            style={{
              fontFamily: p.captionFontFamily,
              fontSize: p.captionFontSize || 14,
              color: "#FFFFFFA6",
            }}
          >
            {p.idleLabel}
          </Text>
        ) : null}
        {p.playing && p.caption ? (
          <View
            style={{
              position: "absolute",
              bottom: 0,
              left: 0,
              right: 0,
              paddingHorizontal: p.captionPadX,
              paddingVertical: p.captionPadY,
              backgroundColor: "#000000AA",
              pointerEvents: "none",
            }}
          >
            <Text
              style={{
                fontFamily: p.captionFontFamily,
                fontSize: p.captionFontSize,
                color: "#F5F3EE",
                numberOfLines: 1,
              }}
            >
              {p.caption}
            </Text>
          </View>
        ) : null}
      </View>
      {p.backShown ? (
        <View
          testID="sports-corner-back"
          accessible
          role="button"
          accessibilityLabel={p.backLabel}
          onPress={p.backAction ? () => send(p.backAction) : undefined}
          style={{
            position: "absolute",
            left: p.backLeft,
            top: p.backTop,
            width: p.backSize,
            height: p.backSize,
            borderRadius: p.backSize / 2,
            backgroundColor: p.backBackground,
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <Image
            src={p.backIcon}
            style={{ width: 22, height: 22, tintColor: "#FFFFFF" }}
          />
        </View>
      ) : null}
    </View>
  );
}

export function sportsRailChrome(panel: SportsFrame) {
  if (!panel.visible || panel.agenda || !panel.rail.visible) return null;
  const r = panel.rail;
  const send = (action: number) => sendSports(panel, action);
  const row = (item: SportsRailItem) => (
    <View
      accessible
      role="tab"
      accessibilityLabel={item.label}
      accessibilityState={{ selected: item.selected }}
      onPress={() => send(item.action)}
      style={{
        height: item.height,
        marginHorizontal: item.sideMargin,
        marginVertical: r.margin,
        paddingHorizontal: r.padding,
        flexDirection: "row",
        alignItems: "center",
        gap: r.gap,
        borderRadius: r.radius,
        backgroundColor: item.background,
        overflow: "hidden",
      }}
    >
      <Image
        src={item.icon}
        style={{
          width: r.iconSize,
          height: r.iconSize,
          flexShrink: 0,
          tintColor: item.color,
        }}
      />
      <Text
        accessibilityElementsHidden={!r.expanded}
        style={{
          color: item.color,
          fontSize: r.textSize,
          fontFamily: r.fontFamily,
          numberOfLines: 1,
          textOverflow: "ellipsis",
          flex: 1,
          opacity: r.expanded ? 1 : 0,
        }}
      >
        {item.label}
      </Text>
    </View>
  );
  return (
    <View
      testID="tsx-sports-rail"
      style={{
        width: r.width,
        flex: 1,
        flexShrink: 0,
        overflow: "hidden",
        paddingVertical: 8,
        backgroundColor: r.background,
      }}
    >
      <View testID="sports-navigation-rail" style={{ flex: 1 }}>
        <View>{r.rows.filter((item) => !item.bottom).map(row)}</View>
        <View style={{ flex: 1 }} />
        <View>{r.rows.filter((item) => item.bottom).map(row)}</View>
      </View>
    </View>
  );
}

export function Sports(panel: SportsFrame) {
  if (!panel.visible) return null;
  const send = (action: number) => sendSports(panel, action);

  const controlButton = (c: SportsItem, group: boolean) => {
    const options = group ? () => send(c.detailsAction) : undefined;
    return (
      <View
        testID={c.id}
        accessible
        focusable
        role={group ? "tab" : c.isSwitch ? "switch" : "button"}
        accessibilityState={
          c.isSwitch ? { checked: c.checked } : { selected: c.active }
        }
        accessibilityLabel={c.title}
        onPress={() => send(c.action)}
        onLongPress={options}
        onContextMenu={options}
        style={{
          backgroundColor: c.active || c.checked ? "#C8DDEB" : "#1B2631",
          paddingHorizontal: 12,
          paddingVertical: 8,
          borderRadius: 6,
          minHeight: panel.agenda ? 48 : undefined,
          flexShrink: 0,
          maxWidth: panel.agenda && !group ? "100%" : undefined,
          justifyContent: "center",
        }}
      >
        <Text
          style={{
            fontSize: 15,
            color: c.active || c.checked ? "#171C20" : "#E8EDF0",
            numberOfLines: panel.agenda ? 1 : undefined,
          }}
        >
          {c.title}
        </Text>
      </View>
    );
  };
  const controls =
    panel.controls.length > 0 ? (
      <View
        testID="sports-controls"
        style={{ flexDirection: "row", flexWrap: "wrap", gap: 8, marginTop: 4 }}
      >
        {panel.controls.map((control) => controlButton(control, false))}
      </View>
    ) : null;

  if (panel.agenda) {
    return (
      <View testID="sports-agenda-chrome">
        <Scroll
          horizontal
          scrollbar={false}
          style={{ height: 54, flexShrink: 0 }}
        >
          <View
            testID="sports-agenda-groups"
            style={{ flexDirection: "row", gap: 6, paddingHorizontal: 12 }}
          >
            {panel.groups.map((group) => controlButton(group, true))}
          </View>
        </Scroll>
        <View testID="sports-agenda-actions" style={{ paddingHorizontal: 12 }}>
          {controls}
        </View>
      </View>
    );
  }

  return (
    <View
      testID="sports-header"
      style={{
        flex: 1,
        gap: 6,
      }}
    >
      {panel.league ? (
        <Text style={{ fontSize: 13, color: "#8EC0E4" }}>{panel.league}</Text>
      ) : null}
      <Text
        testID="sports-focused-event"
        style={{ fontSize: 20, color: "#F5F3EE" }}
      >
        {panel.focusedTitle || panel.title}
      </Text>
      {panel.eventTime ? (
        <Text
          testID="sports-event-time"
          style={{ fontSize: 14, color: "#C4CFD6" }}
        >
          {panel.eventTime}
        </Text>
      ) : null}
      {panel.watchState ? (
        <Text
          testID="sports-watch-state"
          style={{ fontSize: 14, color: "#C4CFD6" }}
        >
          {panel.watchState}
        </Text>
      ) : null}
      {panel.okHint ? (
        <Text
          testID="sports-ok-hint"
          style={{ fontSize: 13, color: "#F5F3EE" }}
        >
          {panel.okHint}
        </Text>
      ) : null}
      {panel.fixtureStatus ? (
        <Text
          testID="sports-fixture-status"
          style={{ fontSize: 13, color: "#F0B5AC" }}
        >
          {panel.fixtureStatus}
        </Text>
      ) : null}
      {controls}
    </View>
  );
}
