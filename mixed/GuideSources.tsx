import { nativeModule, Scroll, Text, View } from "nsh";

import type { GuideSourcesActionItem, GuideSourcesFrame } from "./native";
import { revealAfterLayout } from "./SettingsPageView";
import { PATINA_THEME } from "./settingsTheme";

const { GuideSourcesPilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

function dispatchAction(panel: GuideSourcesFrame, action: number) {
  GuideSourcesPilot.send({
    surface: panel.surface,
    mount: panel.mount,
    version: panel.version,
    action,
  });
}

export function GuideSourcesHeader(panel: GuideSourcesFrame) {
  if (!panel.open) return null;

  return (
    <View testID="guide-sources-pilot-header" style={{ gap: 10 }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
        <Text
          testID="guide-sources-title"
          style={{
            flex: 1,
            fontSize: 24,
            fontWeight: "600",
            color: PATINA_THEME.brightText,
          }}
        >
          {panel.title}
        </Text>
        {panel.close > 0 && panel.closeLabel ? (
          <View
            testID="guide-sources-close"
            accessible
            role="button"
            accessibilityLabel={panel.closeLabel}
            onPress={() => dispatchAction(panel, panel.close)}
            style={{
              minHeight: 48,
              paddingHorizontal: 18,
              alignItems: "center",
              justifyContent: "center",
              borderRadius: 6,
              backgroundColor: PATINA_THEME.restingBg,
            }}
          >
            <Text
              style={{
                fontSize: 16,
                fontWeight: "500",
                color: PATINA_THEME.listText,
              }}
            >
              {panel.closeLabel}
            </Text>
          </View>
        ) : null}
      </View>

      {panel.hint ? (
        <Text
          testID="guide-sources-hint"
          style={{ fontSize: 15, color: PATINA_THEME.secondaryText }}
        >
          {panel.hint}
        </Text>
      ) : null}

      {panel.notice ? (
        <Text
          testID="guide-sources-notice"
          style={{ fontSize: 16, color: PATINA_THEME.error }}
        >
          {panel.notice}
        </Text>
      ) : null}
    </View>
  );
}

export function GuideSourcesModal(panel: GuideSourcesFrame) {
  if (!panel.open || !panel.modalKind) return null;

  const cardId =
    panel.modalKind === "actions"
      ? "guide-source-actions"
      : panel.modalKind === "confirm"
        ? "guide-source-confirm"
        : "guide-source-clear";

  const stepButton = (id: string, symbol: string, action: number) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={symbol}
      onPress={() => dispatchAction(panel, action)}
      style={{
        width: 48,
        height: 44,
        alignItems: "center",
        justifyContent: "center",
        borderRadius: 6,
        backgroundColor: "rgba(255, 255, 255, 0.17)",
      }}
    >
      <Text style={{ fontSize: 18, color: PATINA_THEME.brightText }}>
        {symbol}
      </Text>
    </View>
  );

  const actionRow = (item: GuideSourcesActionItem) => {
    const reveal = revealAfterLayout(item.focused ? "nearest" : undefined);
    return (
      <View
        ref={reveal.ref}
        onLayout={reveal.onLayout}
        testID={item.id}
        accessible
        role="button"
        accessibilityLabel={item.title}
        onPress={() => dispatchAction(panel, item.action)}
        style={{
          flexDirection: "row",
          alignItems: "center",
          minHeight: 48,
          paddingHorizontal: 14,
          paddingVertical: 8,
          borderRadius: 6,
          gap: 8,
          backgroundColor: item.focused
            ? PATINA_THEME.focusedCell
            : PATINA_THEME.restingBg,
        }}
      >
        <Text
          style={{
            flex: 1,
            fontSize: 16,
            fontWeight: "500",
            color: item.focused
              ? item.destructive
                ? PATINA_THEME.errorFocused
                : PATINA_THEME.focusedText
              : item.destructive
                ? PATINA_THEME.error
                : PATINA_THEME.brightText,
          }}
        >
          {item.title}
        </Text>
        {item.stepDown > 0
          ? stepButton(`${item.id}-minus`, "−", item.stepDown)
          : null}
        {item.stepUp > 0
          ? stepButton(`${item.id}-plus`, "+", item.stepUp)
          : null}
      </View>
    );
  };

  const actionsContent = (
    <View style={{ gap: 6 }}>{panel.actions.map(actionRow)}</View>
  );

  return (
    <View
      testID="guide-sources-modal-root"
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
        alignItems: "center",
        justifyContent: "center",
      }}
    >
      <View
        testID="guide-sources-backdrop"
        accessible
        role="button"
        accessibilityLabel="Dismiss"
        onPress={() => dispatchAction(panel, panel.dismiss)}
        style={{
          position: "absolute",
          top: 0,
          right: 0,
          bottom: 0,
          left: 0,
          backgroundColor: "rgba(0, 0, 0, 0.63)",
        }}
      />
      <View
        testID={cardId}
        style={{
          width: 660,
          maxHeight: "95%",
          padding: 20,
          borderRadius: 10,
          gap: 8,
          backgroundColor: "#141D26",
        }}
      >
        <Text
          testID="guide-sources-modal-title"
          style={{
            fontSize: 22,
            fontWeight: "600",
            color: PATINA_THEME.brightText,
          }}
        >
          {panel.modalTitle}
        </Text>
        {panel.modalSubtitle ? (
          <Text
            testID="guide-sources-modal-subtitle"
            style={{ fontSize: 15, color: PATINA_THEME.secondaryText }}
          >
            {panel.modalSubtitle}
          </Text>
        ) : null}
        {panel.modalStatus ? (
          <Text
            testID="guide-sources-modal-status"
            style={{ fontSize: 15, color: PATINA_THEME.secondaryText }}
          >
            {panel.modalStatus}
          </Text>
        ) : null}
        {panel.modalBody ? (
          <Text
            testID="guide-sources-modal-body"
            style={{ fontSize: 16, color: PATINA_THEME.listText }}
          >
            {panel.modalBody}
          </Text>
        ) : null}
        {panel.modalKind === "actions" ? (
          <Scroll
            testID="guide-source-actions-scroll"
            style={{ maxHeight: 420 }}
            contentStyle={{ gap: 6 }}
          >
            {actionsContent}
          </Scroll>
        ) : (
          actionsContent
        )}
      </View>
    </View>
  );
}
