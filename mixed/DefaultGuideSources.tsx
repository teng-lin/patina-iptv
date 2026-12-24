import { Scroll, Text, View, type JSX, type TextStyle, type ViewRef } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

type RenderText = (style: TextStyle) => JSX.Element;

export interface DefaultGuideSourcesHeaderProps {
  renderTitle: RenderText;
  hint: string;
  notice: string;
  closeLabel: string;
  onClose?: () => void;
}

export interface DefaultGuideSourcesAction {
  id: string;
  title: string;
  focused: boolean;
  destructive: boolean;
  onPress: () => void;
  onStepDown?: () => void;
  onStepUp?: () => void;
}

export interface DefaultGuideSourcesModalProps {
  kind: "actions" | "confirm" | "clear";
  renderTitle: RenderText;
  renderSubtitle?: RenderText;
  renderStatus?: RenderText;
  renderBody?: RenderText;
  onDismiss: () => void;
  actions: readonly DefaultGuideSourcesAction[];
}

export function DefaultGuideSourcesHeader(panel: DefaultGuideSourcesHeaderProps) {
  return (
    <View testID="guide-sources-pilot-header" style={{ gap: 10 }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
        {panel.renderTitle({
          flex: 1,
          fontSize: 24,
          fontWeight: "600",
          color: PATINA_THEME.brightText,
        })}
        {panel.onClose && panel.closeLabel ? (
          <View
            testID="guide-sources-close"
            accessible
            role="button"
            accessibilityLabel={panel.closeLabel}
            onPress={panel.onClose}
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

export function DefaultGuideSourcesModal(panel: DefaultGuideSourcesModalProps) {
  const cardId =
    panel.kind === "actions"
      ? "guide-source-actions"
      : panel.kind === "confirm"
        ? "guide-source-confirm"
        : "guide-source-clear";

  const stepButton = (id: string, symbol: string, onPress: () => void) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityLabel={symbol}
      onPress={onPress}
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

  const actionRow = (item: DefaultGuideSourcesAction) => {
    let node: ViewRef | null = null;
    return (
      <View
        ref={current => { node = current; }}
        onLayout={() => {
          if (item.focused && node) {
            node.reveal({ vertical: "nearest", animated: false });
            node = null;
          }
        }}
        testID={item.id}
        accessible
        role="button"
        accessibilityLabel={item.title}
        onPress={item.onPress}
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
        {item.onStepDown
          ? stepButton(`${item.id}-minus`, "−", item.onStepDown)
          : null}
        {item.onStepUp
          ? stepButton(`${item.id}-plus`, "+", item.onStepUp)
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
        onPress={panel.onDismiss}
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
        {panel.renderTitle({
          fontSize: 22,
          fontWeight: "600",
          color: PATINA_THEME.brightText,
        })}
        {panel.renderSubtitle?.({ fontSize: 15, color: PATINA_THEME.secondaryText })}
        {panel.renderStatus?.({ fontSize: 15, color: PATINA_THEME.secondaryText })}
        {panel.renderBody?.({ fontSize: 16, color: PATINA_THEME.listText })}
        {panel.kind === "actions" ? (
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
