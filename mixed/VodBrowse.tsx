import { browseView } from "./FullViews";
import { action, palette, screen, slotSender } from "./ScreenSlot";
import { catalogSlot } from "./SurfaceSlot";
import { Image, nativeModule, Text, View } from "nsh";

import type { VodBrowseFrame, VodBrowseTab, VodBrowseTool } from "./native";

const { VodBrowsePilot } =
  nativeModule<typeof import("./native")>("patina/desktop");

// VOD browse non-virtualized controls (navigation rail, category heading,
// source cycler, search/sort tools) and localized empty copy. Virtualized
// category/poster lists, search input, VOD detail, and policy remain native.
export function vodBrowseText(value: VodBrowseFrame) {
  const { surface, mount, version, scale } = value;
  const send = (action: number) => {
    if (mount && version && action) {
      VodBrowsePilot.send({ surface, mount, version, action });
    }
  };

  if (value.part === "screen") return browseView(value, send);

  if (value.part === "shelf") {
    const kind = value.catalog[0]?.isSeries ? "shows" : "movies";
    const shelfSend = slotSender(kind, send);
    return screen(kind, (draw) =>
      draw(
        Object.freeze({
          kind,
          theme: palette,
          offset: value.catalogOffset,
          total: value.catalogTotal,
          columns: value.columns,
          hasMore: value.hasMore,
          previousPage: action(shelfSend, value.previousPage),
          nextPage: action(shelfSend, value.nextPage),
          cards: Object.freeze(
            value.catalog.map(
              ({
                title,
                isSeries,
                focused,
                completed,
                positionSecs,
                durationSecs,
                action: code,
              }) =>
                Object.freeze({
                  title,
                  isSeries,
                  focused,
                  completed,
                  positionSecs,
                  durationSecs,
                  select: action(shelfSend, code),
                }),
            ),
          ),
        }),
      ),
    );
  }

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
        onPress={() => send(value.action)}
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
        onPress={() => send(value.sourceAction)}
        style={{
          minHeight: value.touchSize,
          paddingHorizontal: Math.round(16 * scale),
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
    const iconSize = Math.round(26 * scale);
    const renderTool = (tool: VodBrowseTool) => {
      const color = tool.focused ? value.focusedColor : value.color;
      return (
        <View
          testID={tool.id}
          accessible
          role="button"
          accessibilityLabel={tool.label}
          onPress={() => send(tool.action)}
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
        style={{ flexDirection: "row", gap: Math.round(12 * scale) }}
      >
        {catalogSlot(value, send)}
        {value.tools.map(renderTool)}
      </View>
    );
  }

  if (value.part === "navigation") {
    const iconSize = Math.round(26 * scale);
    const closeIconSize = Math.round(24 * scale);
    const renderTab = (tab: VodBrowseTab) => {
      const color = tab.focused ? value.focusedColor : value.color;
      return (
        <View
          testID={tab.id}
          accessible
          role="tab"
          accessibilityLabel={tab.label}
          accessibilityState={{ selected: tab.selected }}
          onPress={() => send(tab.action)}
          style={{
            height: Math.round(52 * scale),
            marginHorizontal: Math.round(6 * scale),
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "center",
            gap: Math.round(14 * scale),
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
          paddingVertical: Math.round(24 * scale),
          gap: Math.round(10 * scale),
        }}
      >
        {value.showClose ? (
          <View
            testID="vod-nav-close"
            accessible
            role="button"
            accessibilityLabel={value.closeLabel}
            onPress={() => send(value.closeAction)}
            style={{
              width: value.touchSize,
              height: value.touchSize,
              alignItems: "center",
              justifyContent: "center",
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
