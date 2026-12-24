import { UiUpdates, uiUpdatesAvailable } from "./UiUpdates";
import { available, bundled, Gallery } from "./GuideGallery";
import { windowSize, cleanup, computed, effect, signal, Scroll, Text, View, type JSX, type ScrollRef, type ViewRef } from "nsh";

import type { Frame, Item } from "./native";
import { PATINA_THEME, SETTINGS_LAYOUT } from "./settingsTheme";
import { presentation } from "./Presentation";

export type SendAction = (action: number, id?: string) => void;

type ScrollState = {
  mount: number;
  activePageId: string;
  pagesY: number;
  rowsY: number;
};

const scrollStates = new Map<number, ScrollState>();

function scrollStateFor(panel: Frame): ScrollState {
  const activePageId = panel.pages.find((p) => p.active)?.id ?? "";
  let state = scrollStates.get(panel.surface);
  if (!state || state.mount !== panel.mount) {
    state = { mount: panel.mount, activePageId, pagesY: 0, rowsY: 0 };
    scrollStates.set(panel.surface, state);
  } else if (state.activePageId !== activePageId) {
    state.activePageId = activePageId;
    state.rowsY = 0;
  }
  return state;
}

// An editor commit can produce several frames before the next layout.
// Reveal only a mounted node that actually made it to layout.
export function revealAfterLayout(vertical?: "center" | "nearest") {
  let node: ViewRef | null = null;
  return {
    ref: (current: ViewRef | null) => { node = current; },
    onLayout: () => {
      if (vertical && node) {
        node.reveal({ vertical, animated: false });
        node = null;
      }
    },
  };
}

function restoreScroll(getY: () => number) {
  return (node: ScrollRef | null) => {
    const y = getY();
    if (node && y > 0) {
      node.scrollTo({ y, animated: false });
    }
  };
}

type Sender = (panel: Frame) => SendAction;

function pageTab(read: () => Frame, item: () => Item, sender: Sender) {
  let node: ViewRef | null = null;
  let live = true;
  cleanup(() => { live = false; });
  const textColor = () => item().focused ? PATINA_THEME.focusedText
    : item().active ? read().accentLight
    : item().disabled ? PATINA_THEME.disabledText : PATINA_THEME.listText;
  let laidOut = false;
  const reveal = () => {
    const vertical = item().focused ? "center"
      : item().active && !read().pages.some(p => p.focused) ? "nearest" : undefined;
    if (laidOut && node && vertical) {
      node.reveal({ vertical, animated: false });
    }
  };
  effect(reveal);
  // A keyboard can insert a tab, renumbering every following action.
  // A dim tab may still open a page explaining unavailable options.
  const select = () => {
    if (!live) return;
    const panel = read();
    const current = panel.pages.find(p => p.id === item().id);
    if (current && current.action) sender(panel)(current.action, current.id);
  };
  return (
    <View
      ref={(current) => { node = current; }}
      onLayout={() => { laidOut = true; reveal(); }}
      testID={item().id}
      accessible
      role="tab"
      accessibilityState={{ selected: item().active }}
      accessibilityLabel={item().label || item().title}
      onPress={select}
      style={{
        minHeight: 44,
        justifyContent: "center",
        paddingHorizontal: 12,
        paddingVertical: 8,
        borderRadius: SETTINGS_LAYOUT.rowRadius,
        backgroundColor: item().focused
          ? PATINA_THEME.focusedCell
          : item().active
            ? read().altBg
            : "transparent",
      }}
    >
      <Text
        testID={(item().active ? "active-" : "plain-") + item().id}
        style={{ fontSize: 16 * read().textFactor, color: textColor() }}
      >
        {item().title}
      </Text>
    </View>
  );
}

function rowItem(panel: Frame, item: Item, send: SendAction) {
  const focused = item.focused || item.focusedMore || item.focusedDelete;
  // Keep native frame state and action IDs behind the bound callbacks.
  const palette = {
    textFactor: panel.textFactor,
    accentMain: panel.accentMain,
    accentLight: panel.accentLight,
    altBg: panel.altBg,
  };
  const row = {
    id: item.id,
    title: item.title,
    label: item.label,
    value: item.value,
    note: item.note,
    swatch: item.swatch,
    moreLabel: item.moreLabel,
    deleteLabel: item.deleteLabel,
    heading: item.heading,
    playlist: item.playlist,
    toggle: item.toggle,
    active: item.active,
    disabled: item.disabled,
    focused: item.focused,
    focusedMore: item.focusedMore,
    focusedDelete: item.focusedDelete,
  };
  return presentation().renderDefaultSettingsRow(palette, row, {
    press: () => send(item.action, item.id),
    hold: item.hold ? () => send(item.hold, item.id) : undefined,
    more: item.playlist ? () => send(item.more, "more-" + item.id) : undefined,
    remove: item.playlist ? () => send(item.delete, "delete-" + item.id) : undefined,
  }, revealAfterLayout(focused ? "center" : undefined));
}

function rowsFor(panel: Frame, sender: Sender) {
  const send = sender(panel);
  const mapping = panel.rows.some((r) => r.id.startsWith("mapping-"));
  const scrollState = scrollStateFor(panel);
  return presentation().renderDefaultSettingsRows(
    mapping ? "mapping-list" : "row-list",
    restoreScroll(() => scrollState.rowsY),
    (e) => { scrollState.rowsY = e.offset.y; },
    () => panel.rows.map((r) => rowItem(panel, r, send)),
  );
}

export function SettingsPagesLayout(props: {
  read: () => Frame;
  sender: Sender;
  probeSlot?: JSX.Element;
}) {
  const { read, sender, probeSlot } = props;
  // The host owns the keys, so it also owns whether the guide list is open.
  const gallery = computed(() => read().guidesOpen);
  // A new frame must not remount the button either.
  const guides = computed(() => available() && read().guides !== 0);
  const narrow = () => read().surface === 0 && guides() && windowSize().width < 540;
  const shortGallery = () => gallery() && windowSize().height < 500;
  // A new frame must not remount the panel. It would drop the press the frame carries.
  const updates = computed(() => read().surface === 0 && !gallery() && uiUpdatesAvailable());
  // While the list is open the keys are in it.
  const lit = () => read().guidesFocused && !gallery();
  const closeLabel = () => read().closeLabel || "Close";
  let live = true;
  cleanup(() => { live = false; });
  const close = (id: string) => {
    if (!live) return;
    const panel = read();
    if (panel.form === "pages") sender(panel)(panel.close, id);
  };
  return (
    <View style={{ flex: 1, flexDirection: "row" }}>
      <View
        style={{ flex: 1, backgroundColor: PATINA_THEME.scrim }}
        onPress={() => close("scrim-close")}
      />
      <View
        testID="settings-content"
        style={{
          width: SETTINGS_LAYOUT.panelWidth,
          maxWidth: "92%",
          paddingHorizontal: SETTINGS_LAYOUT.panelPaddingX,
          paddingVertical: SETTINGS_LAYOUT.panelPaddingY,
          gap: SETTINGS_LAYOUT.panelGap,
          backgroundColor: read().panelBg,
        }}
      >
        <View style={{ flexDirection: "row", alignItems: "center", gap: narrow() ? 6 : 16 }}>
          <Text style={{ flexShrink: 1, fontSize: 22 * read().textFactor, color: PATINA_THEME.brightText }}>
            {narrow() && gallery() ? "" : read().title || "Settings"}
          </Text>
          <Text style={{ flex: 1, fontSize: 13 * read().textFactor, color: PATINA_THEME.secondaryText }}>
            {narrow() ? "" : read().hint || ""}
          </Text>
          {probeSlot ?? null}
          {() => read().surface === 0 && guides() ?
            <View testID="guide-plugins" accessible role="button"
              accessibilityLabel={gallery() ? "Back to Settings" : bundled() ? "Guides" : "Plugins"}
              onPress={() => { const panel = read(); if (live && panel.guides) sender(panel)(panel.guides, "guides"); }}
              style={{paddingHorizontal: 14, paddingVertical: 8, borderRadius: 6,
                backgroundColor: lit() ? PATINA_THEME.focusedCell : PATINA_THEME.restingBg}}>
              <Text testID={lit() ? "focused-guides" : "plain-guides"}
                style={{fontSize: 15, color: lit() ? PATINA_THEME.focusedText : PATINA_THEME.listText}}>
                {gallery() ? (narrow() ? "Back" : "Back to Settings") : bundled() ? "Guides" : "Plugins"}
              </Text>
            </View> : null}
          <View
            testID="close"
            accessible
            role="button"
            accessibilityLabel={closeLabel()}
            onPress={() => close("close")}
            style={{
              paddingHorizontal: 14,
              paddingVertical: 8,
              borderRadius: SETTINGS_LAYOUT.rowRadius,
              backgroundColor: PATINA_THEME.restingBg,
            }}
          >
            <Text style={{ fontSize: 15 * read().textFactor, color: PATINA_THEME.listText }}>{closeLabel()}</Text>
          </View>
        </View>

        {() => gallery() ? <Gallery keys={() => read().guidesKeys} /> :
        <View style={{ flex: 1, flexDirection: "row", gap: SETTINGS_LAYOUT.columnsGap }}>
          <Scroll
            ref={restoreScroll(() => scrollStateFor(read()).pagesY)}
            onScroll={(e) => {
              scrollStateFor(read()).pagesY = e.offset.y;
            }}
            style={{ width: SETTINGS_LAYOUT.pagesWidth, maxWidth: "42%" }}
            contentStyle={{ gap: 4 }}
          >
            <Each of={read().pages} key={(p: Item) => p.id}>
              {(item) => pageTab(read, item, sender)}
            </Each>
          </Scroll>
          {rowsFor(read(), sender)}
        </View>}

        {() => updates()
          ? <UiUpdates focused={() => read().updatesFocused} request={() => read().updatesRequest} /> : null}
        {() => shortGallery() ? null : <View
          style={{
            height: SETTINGS_LAYOUT.footerHeight * Math.max(1, read().textFactor),
            paddingHorizontal: 4,
            justifyContent: "center",
          }}
        >
          <Text testID="settings-help" style={{ fontSize: 15 * read().textFactor, color: PATINA_THEME.secondaryText }}>
            {gallery() ? "Use Built-in to restore Patina at any time." : read().message}
          </Text>
        </View>}
      </View>
    </View>
  );
}
