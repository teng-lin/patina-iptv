import { Scroll, Text, View, type JSX, type ScrollRef, type ViewRef } from "nsh";
import { PATINA_THEME, SETTINGS_LAYOUT, valueColor } from "./DefaultTheme";

export type DefaultSettingsPalette = Readonly<{
  textFactor: number;
  accentMain: string;
  accentLight: string;
  altBg: string;
}>;

export type DefaultSettingsRow = Readonly<{
  id: string;
  title: string;
  label?: string;
  value?: string;
  note?: string;
  swatch?: string;
  moreLabel?: string;
  deleteLabel?: string;
  heading?: boolean;
  playlist?: boolean;
  toggle?: boolean;
  active?: boolean;
  disabled?: boolean;
  focused?: boolean;
  focusedMore?: boolean;
  focusedDelete?: boolean;
}>;

export type DefaultSettingsRowActions = Readonly<{
  press: () => void;
  hold?: () => void;
  more?: () => void;
  remove?: () => void;
}>;

/** Bind actions to one item. Playlist focus reveals the whole group of controls. */
export function renderDefaultSettingsRow(
  panel: DefaultSettingsPalette,
  item: DefaultSettingsRow,
  actions: DefaultSettingsRowActions,
  reveal: { ref: (node: ViewRef | null) => void; onLayout: () => void },
) {
  const label = item.label || item.title;
  if (item.heading) {
    return (
      <View
        testID={item.id}
        accessible
        role="header"
        accessibilityLabel={label}
        style={/* css:heading */ {"paddingTop": 10, "paddingBottom": 4, "paddingLeft": 12, "paddingRight": 12}}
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

  const { press, hold } = actions;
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
      onPress={press}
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
        <Text style={{ fontSize: 15 * panel.textFactor, color: valueColor(value, focused, Boolean(item.disabled), panel.accentLight) }}>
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
    onPress: (() => void) | undefined,
  ) => (
    <View
      testID={id}
      accessible
      role="button"
      accessibilityState={{ selected: btnFocused, disabled: item.disabled }}
      accessibilityLabel={btnLabel}
      disabled={item.disabled}
      onPress={onPress}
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
      style={/* css:actions */ {"flexDirection": "row", "alignItems": "center", "gap": 6}}
    >
      {mainRow}
      {roundBtn("more-" + item.id, "…", item.moreLabel || item.title, moreFocused, actions.more)}
      {roundBtn(
        "delete-" + item.id,
        "✕",
        item.deleteLabel || item.title,
        deleteFocused,
        actions.remove,
      )}
    </View>
  );
}

/** The caller owns scroll restoration and the lifetime of the offset. */
export function renderDefaultSettingsRows(
  testID: string,
  ref: (node: ScrollRef | null) => void,
  onScroll: (event: { offset: { y: number } }) => void,
  rows: () => JSX.Element[],
) {
  return (
    <Scroll
      ref={ref}
      onScroll={onScroll}
      testID={testID}
      style={{ flex: 1 }}
      contentStyle={{ gap: 4 }}
    >
      {rows}
    </Scroll>
  );
}
