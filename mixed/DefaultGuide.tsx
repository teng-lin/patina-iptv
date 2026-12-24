import { Text, View, type Accessor } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

export interface DefaultGuideHeaderProps {
  accentColor: Accessor<string>;
  gameTitle: Accessor<string>;
  gameNotice: Accessor<string>;
  channelName: Accessor<string>;
  favorite: Accessor<boolean>;
  programTitle: Accessor<string>;
  sourceLabel: Accessor<string>;
  timeSpan: Accessor<string>;
  timeLeft: Accessor<string>;
  live: Accessor<boolean>;
  progressPct: Accessor<number>;
  description: Accessor<string>;
  menuLabel: Accessor<string>;
  /** Read only the programme identity here. Bind the returned handler to that target. */
  bindMenu: () => () => void;
  slot?: () => ReturnType<typeof View> | null;
}

function GuideHeaderProgram(props: DefaultGuideHeaderProps, openMenu: () => void) {
  return (
    <View
      testID="guide-header-program"
      accessible={Boolean(props.programTitle())}
      accessibilityLabel={props.programTitle()}
      accessibilityActions={
        props.menuLabel()
          ? [{ name: "longpress", label: props.menuLabel() }]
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
        {props.programTitle()}
      </Text>
    </View>
  );
}

export function DefaultGuideHeader(props: DefaultGuideHeaderProps) {
  const accent = () => props.accentColor() || PATINA_THEME.focusedCell;

  return (
    <View
      testID="guide-header-details"
      style={{ flex: 1, overflow: "hidden", gap: 4 }}
    >
      {props.gameTitle() ? (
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
          {props.gameTitle()}
        </Text>
      ) : null}

      {props.gameNotice() ? (
        <Text
          testID="guide-game-notice"
          style={{
            fontSize: 16,
            color: PATINA_THEME.listText,
            flexShrink: 0,
            numberOfLines: 2,
          }}
        >
          {props.gameNotice()}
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
          {props.channelName()}
        </Text>
        <Text
          testID="guide-header-favorite"
          style={{
            flexShrink: 0,
            fontSize: 15,
            color: accent(),
          }}
        >
          {props.favorite() ? "★" : ""}
        </Text>
      </View>

      <View style={{ flexDirection: "row", alignItems: "center", gap: 8 }}>
        {() => GuideHeaderProgram(props, props.bindMenu())}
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
          {props.sourceLabel()}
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
          {props.timeSpan()}
        </Text>
        {props.live() ? (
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
                width: `${props.progressPct()}%`,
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
          {props.timeLeft()}
        </Text>
      </View>

      {() =>
        props.slot?.() ?? (
          <Text
            testID="guide-header-description"
            style={{
              fontSize: 15,
              color: PATINA_THEME.secondaryText,
              numberOfLines: 4,
            }}
          >
            {props.description()}
          </Text>
        )
      }
    </View>
  );
}

export interface DefaultGuideRulerProps {
  dateTime: string;
  dateColor?: string;
  nowLabel: string;
  onNow?: () => void;
}

export function DefaultGuideRuler(props: DefaultGuideRulerProps) {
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
          color: props.dateColor || PATINA_THEME.focusedCell,
          numberOfLines: 1,
        }}
      >
        {props.dateTime}
      </Text>
      {props.onNow && props.nowLabel ? (
        <View
          testID="guide-ruler-now"
          accessible
          role="button"
          accessibilityLabel={props.nowLabel}
          onPress={props.onNow}
          style={{
            paddingHorizontal: 10,
            paddingVertical: 2,
            borderRadius: 4,
            backgroundColor: PATINA_THEME.restingBg,
          }}
        >
          <Text style={{ fontSize: 14, color: PATINA_THEME.secondaryText }}>
            {props.nowLabel}
          </Text>
        </View>
      ) : null}
    </View>
  );
}

export interface DefaultGuideEmptyProps {
  message: string;
  actionId?: string;
  actionLabel: string;
  actionFocused: boolean;
  onAction?: () => void;
}

export function DefaultGuideEmpty(props: DefaultGuideEmptyProps) {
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
        pointerEvents: props.onAction ? "box-none" : "none",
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
        {props.message}
      </Text>
      {props.onAction && props.actionLabel ? (
        <View
          testID={props.actionId || "guide-empty-action"}
          accessible
          role="button"
          accessibilityLabel={props.actionLabel}
          accessibilityState={{ selected: props.actionFocused }}
          onPress={props.onAction}
          style={{
            minHeight: 48,
            paddingHorizontal: 20,
            alignItems: "center",
            justifyContent: "center",
            borderRadius: 6,
            backgroundColor: props.actionFocused
              ? PATINA_THEME.focusedCell
              : PATINA_THEME.restingBg,
          }}
        >
          <Text
            style={{
              fontSize: 16,
              fontWeight: "500",
              color: props.actionFocused
                ? PATINA_THEME.focusedText
                : PATINA_THEME.listText,
            }}
          >
            {props.actionLabel}
          </Text>
        </View>
      ) : null}
    </View>
  );
}
