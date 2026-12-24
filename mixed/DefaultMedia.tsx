import { Image, Text, View } from "nsh";
import type { ImageAsset, JSX } from "nsh";
import { PATINA_THEME } from "./DefaultTheme";

export interface DefaultMediaAction {
  id: string;
  title: string;
  selected: boolean;
  highlighted: boolean;
  /** Omit to display a disabled action. */
  onPress?: () => void;
}

export interface DefaultMediaDetailProps {
  visible: boolean;
  title: string;
  metadata: string;
  plot: string;
  titleSize: number;
  bodySize: number;
  gap: number;
  titlePaddingRight: number;
  buttonHeight: number;
  buttonPaddingX: number;
  buttonRadius: number;
  buttonTextSize: number;
  /** The vod-season control is rendered separately from the header. */
  seasonOnly: boolean;
  actions: readonly DefaultMediaAction[];
}

export function DefaultMediaDetail(panel: DefaultMediaDetailProps) {
  if (!panel.visible) return null;

  const actionButton = (item: DefaultMediaAction) => (
    <View
      testID={item.id}
      accessible
      role="button"
      accessibilityLabel={item.title}
      accessibilityState={{
        selected: item.selected,
        disabled: !item.onPress,
      }}
      disabled={!item.onPress}
      onPress={() => item.onPress?.()}
      style={{
        minHeight: panel.buttonHeight,
        paddingHorizontal: panel.buttonPaddingX,
        borderRadius: panel.buttonRadius,
        alignItems: "center",
        justifyContent: "center",
        backgroundColor: item.highlighted
          ? PATINA_THEME.focusedCell
          : PATINA_THEME.restingBg,
      }}
    >
      <Text
        style={{
          fontSize: panel.buttonTextSize,
          fontWeight: "500",
          color: item.highlighted
            ? PATINA_THEME.focusedText
            : PATINA_THEME.listText,
        }}
      >
        {item.title}
      </Text>
    </View>
  );

  if (panel.seasonOnly) {
    const season = panel.actions.find((item) => item.id === "vod-season");
    return season ? actionButton(season) : null;
  }

  return (
    <View
      testID="vod-pilot-detail-header"
      style={{
        gap: panel.gap,
      }}
    >
      <Text
        testID="vod-pilot-title"
        accessible
        role="header"
        style={{
          fontSize: panel.titleSize,
          fontWeight: "500",
          numberOfLines: 1,
          paddingRight: panel.titlePaddingRight,
          color: PATINA_THEME.listText,
        }}
      >
        {panel.title}
      </Text>
      {panel.metadata ? (
        <Text
          testID="vod-pilot-metadata"
          style={{
            fontSize: panel.bodySize,
            color: PATINA_THEME.secondaryText,
          }}
        >
          {panel.metadata}
        </Text>
      ) : null}
      {panel.plot ? (
        <Text
          testID="vod-pilot-plot"
          style={{
            fontSize: panel.bodySize,
            numberOfLines: 4,
            color: PATINA_THEME.secondaryText,
          }}
        >
          {panel.plot}
        </Text>
      ) : null}
      {panel.actions.length > 0 ? (
        <View
          testID="vod-pilot-actions"
          style={{
            flexDirection: "row",
            flexWrap: "wrap",
            gap: panel.gap,
            paddingTop: panel.gap,
          }}
        >
          {panel.actions
            .filter((item) => item.id !== "vod-season")
            .map(actionButton)}
        </View>
      ) : null}
    </View>
  );
}

export interface DefaultMediaTool {
  id: string;
  label: string;
  icon: string | ImageAsset;
  focused: boolean;
  onPress: () => void;
}

export interface DefaultMediaTab extends DefaultMediaTool {
  selected: boolean;
}

interface MediaText {
  fontFamily: string;
  fontSize: number;
  color: string;
}

interface MediaControls extends MediaText {
  focusedColor: string;
  focusedBg: string;
  touchSize: number;
  radius: number;
  scale: number;
}

export type DefaultMediaBrowseProps =
  | (MediaText & { part: "empty"; text: string })
  | (MediaText & {
      part: "heading";
      text: string;
      touchSize: number;
      radius: number;
      onPress: () => void;
    })
  | (MediaControls & {
      part: "source";
      sourceLabel: string;
      sourceFocused: boolean;
      onPress: () => void;
    })
  | (MediaControls & {
      part: "tools";
      tools: readonly DefaultMediaTool[];
      renderCatalog?: () => JSX.Element | null;
    })
  | (MediaControls & {
      part: "navigation";
      navWidth: number;
      navExpanded: boolean;
      panelBg: string;
      showClose: boolean;
      closeLabel: string;
      closeIcon: string | ImageAsset;
      onClose: () => void;
      tabs: readonly DefaultMediaTab[];
    });

export function DefaultMediaBrowse(value: DefaultMediaBrowseProps) {
  if (value.part === "empty") {
    return (
      <Text
        testID="tsx-vod-browse-empty"
        style={{
          fontFamily: value.fontFamily,
          fontSize: value.fontSize,
          color: value.color,
        }}
      >
        {value.text}
      </Text>
    );
  }

  if (value.part === "heading") {
    return (
      <View
        testID="vod-browse-heading"
        accessible
        role="button"
        accessibilityLabel={value.text}
        onPress={value.onPress}
        style={{
          minHeight: value.touchSize,
          justifyContent: "center",
          borderRadius: value.radius,
        }}
      >
        <Text
          testID="tsx-vod-browse-heading"
          style={{
            fontFamily: value.fontFamily,
            fontSize: value.fontSize,
            color: value.color,
            numberOfLines: 1,
          }}
        >
          {value.text}
        </Text>
      </View>
    );
  }

  if (value.part === "source") {
    const color = value.sourceFocused ? value.focusedColor : value.color;
    return (
      <View
        testID="tsx-vod-browse-source"
        accessible
        role="button"
        accessibilityLabel={value.sourceLabel}
        onPress={value.onPress}
        style={{
          minHeight: value.touchSize,
          paddingHorizontal: Math.round(16 * value.scale),
          justifyContent: "center",
          borderRadius: value.radius,
          backgroundColor: value.sourceFocused
            ? value.focusedBg
            : "transparent",
        }}
      >
        <Text
          style={{
            fontFamily: value.fontFamily,
            fontSize: value.fontSize,
            color,
            numberOfLines: 1,
          }}
        >
          {value.sourceLabel}
        </Text>
      </View>
    );
  }

  if (value.part === "tools") {
    const iconSize = Math.round(26 * value.scale);
    const renderTool = (tool: DefaultMediaTool) => {
      const color = tool.focused ? value.focusedColor : value.color;
      return (
        <View
          testID={tool.id}
          accessible
          role="button"
          accessibilityLabel={tool.label}
          onPress={tool.onPress}
          style={{
            width: value.touchSize,
            height: value.touchSize,
            borderRadius: value.radius,
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: tool.focused ? value.focusedBg : "transparent",
          }}
        >
          <Image
            src={tool.icon}
            style={{ width: iconSize, height: iconSize, tintColor: color }}
          />
        </View>
      );
    };
    return (
      <View
        testID="tsx-vod-browse-tools"
        style={{ flexDirection: "row", gap: Math.round(12 * value.scale) }}
      >
        {value.renderCatalog?.() ?? null}
        {value.tools.map(renderTool)}
      </View>
    );
  }

  if (value.part === "navigation") {
    const iconSize = Math.round(26 * value.scale);
    const closeIconSize = Math.round(26 * value.scale);
    const renderTab = (tab: DefaultMediaTab) => {
      const color = tab.focused ? value.focusedColor : value.color;
      return (
        <View
          testID={tab.id}
          accessible
          role="tab"
          accessibilityLabel={tab.label}
          accessibilityState={{ selected: tab.selected }}
          onPress={tab.onPress}
          style={{
            height: Math.round(52 * value.scale),
            marginHorizontal: Math.round(6 * value.scale),
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "center",
            gap: Math.round(14 * value.scale),
            borderRadius: value.radius,
            backgroundColor: tab.focused ? value.focusedBg : "transparent",
          }}
        >
          <Image
            src={tab.icon}
            style={{ width: iconSize, height: iconSize, tintColor: color }}
          />
          {value.navExpanded ? (
            <Text
              style={{
                fontFamily: value.fontFamily,
                fontSize: value.fontSize,
                color,
                numberOfLines: 1,
              }}
            >
              {tab.label}
            </Text>
          ) : null}
        </View>
      );
    };
    return (
      <View
        testID="tsx-vod-browse-nav"
        style={{
          width: value.navWidth,
          height: "100%",
          flexShrink: 0,
          backgroundColor: value.panelBg,
          paddingTop: Math.round(16 * value.scale),
          paddingBottom: Math.round(24 * value.scale),
          gap: Math.round(10 * value.scale),
        }}
      >
        {value.showClose ? (
          <View
            testID="vod-nav-close"
            accessible
            role="button"
            accessibilityLabel={value.closeLabel}
            onPress={value.onClose}
            style={{
              width: value.touchSize,
              height: value.touchSize,
              marginLeft: Math.round(20 * value.scale),
              alignItems: "center",
              justifyContent: "center",
              borderRadius: value.touchSize / 2,
              backgroundColor: PATINA_THEME.restingBg,
            }}
          >
            <Image
              src={value.closeIcon}
              style={{
                width: closeIconSize,
                height: closeIconSize,
                tintColor: value.color,
              }}
            />
          </View>
        ) : null}
        <View style={{ flex: 1 }} />
        {value.tabs.map(renderTab)}
        <View style={{ flex: 1 }} />
      </View>
    );
  }

  return null;
}
