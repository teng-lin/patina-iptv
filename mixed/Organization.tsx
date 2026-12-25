import { cleanup, computed, effect, Image, List, Scroll, signal, Text, View, type ListRef } from "nsh";
import { Input } from "nsh/base";
import type { OrganizationCommand, OrganizationControl, OrganizationFrame, OrganizationPilotModule } from "./native";
import { BACK_BUTTON_STYLE, BACK_ICON, BACK_ICON_STYLE } from "./DefaultTheme";
import { PATINA_THEME } from "./settingsTheme";
import { presentation } from "./Presentation";
import { popups } from "./ScreenSlot";
import { EDITOR_FONT, EditorButton } from "./EditorButton";

/** The installed guide's look, or Patina's. */
const look = (frame: OrganizationFrame) => popups()?.look ?? {
  panel: frame.panelBg, text: PATINA_THEME.listText, muted: PATINA_THEME.secondaryText, button: PATINA_THEME.restingBg, radius: 6,
};

function command(frame: OrganizationFrame, action: number, input = "", edited = false): OrganizationCommand {
  return { surface: frame.surface, mount: frame.mount, version: frame.version, action, input, edited };
}

function button(
  frame: OrganizationFrame, item: OrganizationControl, api: OrganizationPilotModule, id: string,
  revealFocus = false,
) {
  return <EditorButton testID={id} label={item.label} focused={item.focused}
    disabled={item.action === 0} revealFocus={revealFocus} size={frame.buttonSize} scale={frame.scale}
    presentation="organization" onPress={() => api.send(command(frame, item.action))} />;
}

function buttonSlot(frame: OrganizationFrame, item: OrganizationControl, api: OrganizationPilotModule, id: string) {
  const { buttonSize, scale } = frame;
  const stamp = command(frame, item.action);
  const { label, focused, action } = item;
  return () => <EditorButton testID={id} label={label} focused={focused}
    disabled={action === 0} size={buttonSize} scale={scale} presentation="organization"
    onPress={() => api.send({ ...stamp })} />;
}

function arrowSlot(frame: OrganizationFrame, item: OrganizationControl, api: OrganizationPilotModule) {
  const stamp = command(frame, item.action);
  const { label, action } = item;
  return () => <View testID="organization-close" accessible role="button" accessibilityLabel={label}
    accessibilityState={{ disabled: action === 0 }} style={BACK_BUTTON_STYLE}
    onPress={() => { if (action) api.send({ ...stamp }); }}>
    <Image src={BACK_ICON} style={BACK_ICON_STYLE} />
  </View>;
}

function header(frame: OrganizationFrame, api: OrganizationPilotModule) {
  if (!frame.mount || frame.placement === "modal") return null;
  const own = popups()?.look;
  if (own) {
    const line = (text: string, size: number, color: string, weight: "400" | "700" = "400") =>
      text ? <Text style={{ fontSize: size, color, fontWeight: weight }}>{text}</Text> : null;
    return <View testID="tsx-organization-header" accessibilityElementsHidden={!!frame.modal} style={{ gap: 4 }}>
      <View style={{ flexDirection: "row", alignItems: "center", gap: 12 }}>
        {frame.close ? arrowSlot(frame, frame.close, api)() : null}
        <View style={{ flex: 1, minWidth: 0 }}>
          {line(frame.title, 24, own.text, "700")}
          {line(frame.scope, 15, own.muted)}
        </View>
      </View>
      {line(frame.caption, 14, own.muted)}
      {line(frame.empty, 16, own.text)}
      {line(frame.visibility, 13, own.muted)}
    </View>;
  }
  return presentation().DefaultOrganizationHeader({
    title: frame.title,
    scope: frame.scope,
    caption: frame.caption,
    empty: frame.empty,
    visibility: frame.visibility,
    screen: frame.placement === "screen",
    inline: frame.placement === "inline",
    covered: !!frame.modal,
    scale: frame.scale,
    titleSize: frame.titleSize,
    buttonSize: frame.buttonSize,
    captionSize: frame.captionSize,
    renderClose: frame.close ? arrowSlot(frame, frame.close, api) : undefined,
  });
}

function controls(frame: OrganizationFrame, api: OrganizationPilotModule) {
  if (!frame.mount || !frame.controls.length) return null;
  const slots = frame.controls.map((item, i) => buttonSlot(frame, item, api, `organization-control-${i}`));
  return presentation().DefaultOrganizationControls({
    scale: frame.scale,
    panel: frame.placement === "panel",
    hasVisibility: !!frame.visibility,
    renderButtons: () => slots.map(render => render()),
  });
}

function ChoiceSheet(props: { read: () => OrganizationFrame; api: OrganizationPilotModule }) {
  const { read, api } = props;
  const actions = read().modal === "actions";
  const focused = computed(() => read().choices.findIndex((item) => item.focused));
  const count = computed(() => read().choices.length);
  const positions = computed(() => Array.from({ length: count() }, (_, index) => index));
  let list: ListRef | null = null;
  const reveal = () => {
    const index = focused();
    if (index >= 0) list?.scrollToIndex({ index, viewPosition: 0.5, animated: false });
  };
  if (actions) effect(reveal);
  return <View testID={`tsx-organization-${read().modal}`} style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, alignItems: "center", justifyContent: "center" }}>
    {() => {
      const frame = read();
      return <View testID="organization-backdrop" onPress={frame.dismiss ? () => api.send(command(frame, frame.dismiss)) : undefined}
        style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, backgroundColor: PATINA_THEME.scrim }} />;
    }}
    <View style={{ width: 620 * read().scale, maxWidth: "95%", maxHeight: "90%", padding: 24 * read().scale,
      borderRadius: 16 * read().scale, backgroundColor: look(read()).panel, gap: 12 * read().scale }}>
      <Text style={{ fontFamily: EDITOR_FONT, fontSize: read().titleSize, color: look(read()).text }}>{read().modalTitle}</Text>
      {actions ? (
        <List testID="organization-native-actions" each={positions()} keyExtractor={(index) => String(index)}
          ref={(ref) => { list = ref; }} onLayout={reveal} estimatedItemSize={52 * read().scale}
          style={{ height: 420 * read().scale, flexShrink: 1 }} contentStyle={{ gap: 4 * read().scale }}>
          {(position) => <View>{() => {
            const frame = read();
            const index = position();
            const item = frame.choices[index];
            // Take the action and stamp from the same frame even when a cell is recycled.
            return item ? button(frame, item, api, `organization-choice-${index}`) : null;
          }}</View>}
        </List>
      ) : (
        <Scroll style={{ maxHeight: 420 * read().scale }} contentStyle={{ gap: 4 * read().scale }}>
          {() => {
            const frame = read();
            return frame.choices.map((item, i) => button(frame, item, api, `organization-choice-${i}`, true));
          }}
        </Scroll>
      )}
    </View>
  </View>;
}

function NameSheet(props: { read: () => OrganizationFrame; api: OrganizationPilotModule }) {
  const { read, api } = props;
  const opening = read();
  const draft = signal(opening.initial);
  let edited = false;
  let seen = opening.commitRequest;
  let live = true;
  cleanup(() => { live = false; });
  const current = (frame: OrganizationFrame) => live && frame.modal === "name" &&
    frame.mount === opening.mount && frame.nameGeneration === opening.nameGeneration;
  const save = (submit: boolean) => {
    const frame = read();
    if (!current(frame) || !frame.nameSave?.action) return;
    (submit ? api.submit : api.send)(command(frame, frame.nameSave.action, draft(), edited));
  };
  effect(() => { const request = read().commitRequest; if (request !== seen) { seen = request; save(true); } });
  return <View testID="organization-name-sheet" style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, alignItems: "center", justifyContent: "center" }}>
    <View testID="organization-backdrop" onPress={() => { const p = read(); if (current(p) && p.dismiss) api.send(command(p, p.dismiss)); }}
      style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, backgroundColor: PATINA_THEME.scrim }} />
    <View testID="tsx-organization-name" style={{ width: 620, maxWidth: "95%", padding: 24, gap: 12, borderRadius: 16, backgroundColor: look(read()).panel }}>
      <Text style={{ fontFamily: EDITOR_FONT, fontSize: read().titleSize, color: look(read()).text }}>{read().modalTitle}</Text>
      <Input testID="edit" autoFocus autoCapitalize="none" autoCorrect={false} accessibilityLabel={read().modalTitle}
        value={draft()} placeholder={read().placeholder} onChange={({ value }) => { if (live) { edited = true; draft.set(value); } }}
        onSubmit={() => save(true)} style={{ height: 48, paddingHorizontal: 12, backgroundColor: read().altBg,
          borderRadius: 6, borderWidth: 1, borderColor: read().accent, color: look(read()).text, fontSize: read().buttonSize }} />
      <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: 8 }}>
        <View testID="cancel" accessible role="button" accessibilityLabel={read().nameCancel?.label ?? ""}
          onPress={() => { const p = read(); if (current(p) && p.nameCancel?.action) api.send(command(p, p.nameCancel.action)); }}
          style={{ padding: 12, backgroundColor: look(read()).button, borderRadius: look(read()).radius }}><Text style={{ color: look(read()).text, fontSize: read().buttonSize }}>{read().nameCancel?.label}</Text></View>
        <View testID="done" accessible role="button" accessibilityLabel={read().nameSave?.label ?? ""} onPress={() => save(false)}
          style={{ padding: 12, backgroundColor: look(read()).button, borderRadius: look(read()).radius }}><Text style={{ color: look(read()).text, fontSize: read().buttonSize }}>{read().nameSave?.label}</Text></View>
      </View>
    </View>
  </View>;
}

export function organizationChrome(read: () => OrganizationFrame, api: OrganizationPilotModule) {
  // The rename field owns its draft for the open editor, independent of theme
  // and viewport revisions. A replaced opening mounts a fresh field.
  const modal = computed(() => {
    const frame = read();
    return frame.modal ? `${frame.modal}:${frame.mount}:${frame.nameGeneration}` : "";
  });
  return {
    header: <View>{() => header(read(), api)}</View>,
    controls: <View>{() => controls(read(), api)}</View>,
    modal: <View testID="tsx-organization-modal" style={{ position: "absolute", top: 0, right: 0, bottom: 0, left: 0, pointerEvents: "box-none" }}>
      {() => modal().startsWith("name:") ? <NameSheet read={read} api={api} />
        : modal() ? <ChoiceSheet read={read} api={api} /> : null}
    </View>,
  };
}
