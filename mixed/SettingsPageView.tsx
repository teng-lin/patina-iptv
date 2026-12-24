import { available, Gallery } from "./GuideGallery";
import { windowSize, cleanup, effect, signal, Scroll, Text, View, type JSX, type ScrollRef, type ViewRef } from "nsh";

import type { Frame, Item } from "./native";
import { PATINA_THEME, SETTINGS_LAYOUT, valueColor } from "./settingsTheme";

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
  const label = item.label || item.title;
  if (item.heading) {
    return (
      <View
        testID={item.id}
        accessible
        role="header"
        accessibilityLabel={label}
        style={{ paddingTop: 10, paddingBottom: 4, paddingHorizontal: 12 }}
      >
        <Text style={{ fontSize: 13 * panel.textFactor, color: PATINA_THEME.secondaryText }}>
          {item.title}
        </Text>
      </View>
    );
  }

  const focused = Boolean(item.focused);
  const moreFocused = Boolean(item.focusedMore);
  const deleteFocused = Boolean(item.focusedDelete);
  const rowFocused = focused || moreFocused || deleteFocused;
  const titleColor = focused
    ? item.disabled
      ? PATINA_THEME.focusedDisabled
      : PATINA_THEME.focusedText
    : item.disabled
      ? PATINA_THEME.disabledText
      : PATINA_THEME.listText;
  const noteColor = focused ? PATINA_THEME.focusedSecondary : PATINA_THEME.secondaryText;
  const value = item.value ?? "";
  const note = item.note ?? "";
  const swatch = item.swatch ?? "";
  const role = item.toggle ? "switch" : item.playlist ? "checkbox" : "button";
  const a11yState =
    item.toggle || item.playlist
      ? { checked: item.active, disabled: item.disabled }
      : { selected: focused, disabled: item.disabled };

  const reveal = revealAfterLayout(rowFocused ? "center" : undefined);
  const hold = item.hold ? () => send(item.hold, item.id) : undefined;
  const mainRow = (
    <View
      ref={item.playlist ? () => {} : reveal.ref}
      onLayout={item.playlist ? () => {} : reveal.onLayout}
      testID={item.id}
      accessible
      role={role}
      accessibilityState={a11yState}
      accessibilityLabel={label}
      disabled={item.disabled}
      onPress={() => send(item.action, item.id)}
      onLongPress={hold}
      onContextMenu={hold}
      style={{
        flex: 1,
        flexDirection: "row",
        alignItems: "center",
        gap: 12,
        minHeight: note ? 60 : 48,
        paddingHorizontal: 12,
        paddingVertical: 8,
        borderRadius: SETTINGS_LAYOUT.rowRadius,
        backgroundColor: focused ? PATINA_THEME.focusedCell : PATINA_THEME.restingBg,
      }}
    >
      {item.playlist ? (
        <View
          style={{
            width: 20,
            height: 20,
            borderRadius: 4,
            borderWidth: 1,
            borderColor: titleColor,
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: item.active ? panel.accentMain : "transparent",
          }}
        >
          <Text style={{ fontSize: 13 * panel.textFactor, color: PATINA_THEME.brightText }}>
            {item.active ? "✓" : ""}
          </Text>
        </View>
      ) : null}
      <View style={{ flex: 1, gap: 2 }}>
        <Text
          testID={(item.active ? "active-" : "plain-") + item.id}
          style={{ fontSize: 16 * panel.textFactor, color: titleColor }}
        >
          {item.title}
        </Text>
        {note ? (
          <Text style={{ fontSize: 13 * panel.textFactor, color: noteColor }}>{note}</Text>
        ) : null}
      </View>
      {swatch ? (
        <View
          style={{
            width: SETTINGS_LAYOUT.swatchSize,
            height: SETTINGS_LAYOUT.swatchSize,
            borderRadius: 3,
            borderWidth: 1,
            borderColor: titleColor,
            backgroundColor: swatch,
          }}
        />
      ) : null}
      {value ? (
        <Text style={{ fontSize: 15 * panel.textFactor, color: valueColor(value, focused, item.disabled, panel.accentLight) }}>
          {value}
        </Text>
      ) : null}
    </View>
  );

  if (!item.playlist) {
    return mainRow;
  }

  const roundBtn = (
    id: string,
    glyph: string,
    btnLabel: string,
    btnFocused: boolean,
    btnAction: number,
  ) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityState={{ selected: btnFocused, disabled: item.disabled }}
      accessibilityLabel={btnLabel}
      disabled={item.disabled}
      onPress={() => send(btnAction, id)}
      style={{
        width: SETTINGS_LAYOUT.roundButtonSize,
        height: SETTINGS_LAYOUT.roundButtonSize,
        borderRadius: SETTINGS_LAYOUT.roundButtonSize / 2,
        alignItems: "center",
        justifyContent: "center",
        backgroundColor: btnFocused ? PATINA_THEME.focusedCell : panel.altBg,
      }}
    >
      <Text
        style={{
          fontSize: 16 * panel.textFactor,
          color: btnFocused ? PATINA_THEME.focusedText : PATINA_THEME.brightText,
        }}
      >
        {glyph}
      </Text>
    </View>
  );

  return (
    <View
      ref={reveal.ref}
      onLayout={reveal.onLayout}
      style={{ flexDirection: "row", alignItems: "center", gap: 6 }}
    >
      {mainRow}
      {roundBtn("more-" + item.id, "…", item.moreLabel || item.title, moreFocused, item.more)}
      {roundBtn(
        "delete-" + item.id,
        "✕",
        item.deleteLabel || item.title,
        deleteFocused,
        item.delete,
      )}
    </View>
  );
}

function rowsFor(panel: Frame, sender: Sender) {
  const send = sender(panel);
  const mapping = panel.rows.some((r) => r.id.startsWith("mapping-"));
  const scrollState = scrollStateFor(panel);
  return (
    <Scroll
      ref={restoreScroll(() => scrollState.rowsY)}
      onScroll={(e) => {
        scrollState.rowsY = e.offset.y;
      }}
      testID={mapping ? "mapping-list" : "row-list"}
      style={{ flex: 1 }}
      contentStyle={{ gap: 4 }}
    >
      {panel.rows.map((r) => rowItem(panel, r, send))}
    </Scroll>
  );
}

export function SettingsPagesLayout(props: {
  read: () => Frame;
  sender: Sender;
  probeSlot?: JSX.Element;
}) {
  const { read, sender, probeSlot } = props;
  const gallery = signal(false);
  const narrow = () => read().surface === 0 && available() && windowSize().width < 540;
  const shortGallery = () => gallery() && windowSize().height < 500;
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
          {() => read().surface === 0 && available() ?
            <View testID="guide-plugins" accessible role="button"
              accessibilityLabel={gallery() ? "Back to Settings" : "Plugins"}
              onPress={() => gallery.set(!gallery())}
              style={{paddingHorizontal: 14, paddingVertical: 8, borderRadius: 6,
                backgroundColor: PATINA_THEME.focusedCell}}>
              <Text style={{fontSize: 15, color: PATINA_THEME.focusedText}}>
                {gallery() ? (narrow() ? "Back" : "Back to Settings") : "Plugins"}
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

        {() => gallery() ? <Gallery /> :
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
