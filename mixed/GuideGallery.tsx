import { cleanup, signal, Storage, Scroll, Text, View, windowSize, type ViewRef } from "nsh";
import { PATINA_THEME as colors } from "./settingsTheme";
import type { Hooks } from "./PluginReload";

type Entry = Readonly<{
  id: string;
  title: string;
  installed: boolean;
  updateAvailable?: boolean;
  bundled?: boolean;
}>;
type Action = "apply" | "update" | "remove";
type Install = (module: unknown, hooks?: Hooks) => void;
type Load = (id: string, local?: boolean) => Promise<unknown>;
const key = "patina.guide-gallery.v1";
const builtin = { id: "builtin", title: "Built-in", installed: true };
const entries = signal<readonly Entry[]>([]);
const active = signal(builtin.id);
const busy = signal("");
const status = signal("");
let request = 0;
let change: (entry: Entry, action?: Action, startup?: boolean) => Promise<false | void>;
export const available = () => entries().length > 0;

// Desktop imports are host commands. Bundled guides use static imports only.
// The host owns the catalog, network, integrity checks and private cache.
export async function startGallery(load: Load, install: Install) {
  const index = await load("index") as { entries: Entry[] };
  if (!Array.isArray(index.entries)) return;
  const visible = index.entries.filter(e => e.id === "cinema" || e.id === "uhf");
  // NSH caches successful imports by name. A repeated operation must reach the host.
  const command = (id: string, local = false) => load(id + "-" + ++request, local);
  type Choice = { id: string; module: unknown; previous?: boolean };
  // After publication the old module can still draw, but its id now loads the replacement.
  const updated = new Set<string>();
  const restorable = (choice: Choice) =>
    choice.previous && updated.has(choice.id) ? builtin.id : choice.id;
  const original: Choice = { id: builtin.id, module: {api: 0} };
  let confirmed = original;
  let rollback = original;
  let revision = {};
  let write = Promise.resolve();
  const remember = (id: string) => {
    const pending: Promise<void> = write.then(() => Storage.setItem(key, id)).catch(() => {
      if (write === pending) status.set("Could not save this choice for next time.");
    });
    write = pending;
  };
  function apply(choice: Choice, fallback: Choice, restoring = false) {
    const prior = revision;
    const mine = {};
    revision = mine;
    let accepted = false;
    const drawn = () => {
      if (revision !== mine || accepted) return;
      accepted = true;
      confirmed = choice;
      remember(restorable(choice));
      if (restoring) void load("ready").catch(() => {});
    };
    const failed = () => {
      if (revision !== mine) return;
      confirmed = rollback;
      try {
        apply(rollback, original);
      } catch {
        apply(original, original);
      }
      remember(restorable(confirmed));
      status.set("Guide could not display. Previous guide restored.");
    };
    const previous = rollback;
    rollback = fallback;
    try {
      install(choice.module, choice === original ? undefined : {drawn, failed});
    } catch (error) {
      if (revision === mine) {
        revision = prior;
        rollback = previous;
      }
      throw error;
    }
    if (revision !== mine) return false;
    if (choice === original) drawn();
    active.set(choice.id);
    return true;
  }
  function mark(entry: Entry, installed: boolean, updateAvailable = false) {
    entries.set(entries().map(e => e === entry ? {...e, installed, updateAvailable} : e));
  }
  change = async (entry, action = "apply", startup = false): Promise<false | void> => {
    if (busy() || (entry !== builtin && !entries().includes(entry))) return false;
    if (action === "apply" && active() === entry.id) return false;
    if (action !== "apply" && (!entry.installed || entry.bundled || entry === builtin)) return false;
    if (action === "update" && !entry.updateAvailable) return false;
    busy.set(entry.id);
    status.set(action === "remove" ? "Removing guide…" : action === "update" ? "Updating guide…" :
      entry.installed ? "Applying guide…" : "Downloading and verifying guide…");
    let loaded = false;
    try {
      if (action === "remove") {
        const reply = await command("remove-" + entry.id) as {removed?: boolean};
        if (reply?.removed !== true) throw Error("Removal refused");
        // A pending guide can still fail after its previous guide was removed.
        if (rollback.id === entry.id) rollback = original;
        if (active() === entry.id) apply(original, original);
        else if (confirmed.id === entry.id || (saved === entry.id && confirmed === original)) {
          confirmed = original;
          remember(original.id);
        }
        mark(entry, false);
        status.set(entry.title + " removed.");
        return;
      }
      const restoring = startup && !entry.bundled;
      const module = entry === builtin ? original.module :
        entry.bundled ? await load(entry.id, true) :
        action === "update" ? await command("update-" + entry.id) :
        restoring ? await command("restore-" + entry.id) :
        await command(entry.id, entry.installed);
      loaded = true;
      if (restoring && (module as {paused?: boolean})?.paused === true) {
        status.set(entry.title + " startup paused. Choose Apply to try again.");
        return;
      }
      if (entry !== builtin && (module as {api?: number})?.api !== 5) throw Error("Invalid guide");
      if (action === "update") {
        updated.add(entry.id);
        if (confirmed.id === entry.id || (saved === entry.id && confirmed === original))
          remember(original.id);
        mark(entry, true);
        if (active() !== entry.id) {
          status.set(entry.title + " updated.");
          return;
        }
      }
      const choice = entry === builtin ? original :
        {id: entry.id, module, previous: action !== "update" && !!entry.updateAvailable};
      if (!apply(choice, confirmed, restoring)) return;
      if (!entry.installed) mark(entry, true);
      status.set(entry.title + " is active. Close Settings to view it.");
    } catch {
      if (!loaded && action === "apply" && entry.installed && !entry.bundled) mark(entry, false);
      status.set(action === "remove" ? "Could not remove the guide. Try again." :
        action === "update" ? "Could not update the guide. Try again." :
        "Could not load the verified guide. Check your connection and try again.");
    } finally {
      busy.set("");
    }
  };
  const saved = await Storage.getItem(key).catch(() => null);
  const restore = visible.find(e => e.installed && e.id === saved);
  entries.set(visible);
  if (restore) await change(restore, "apply", true);
}

export function Gallery() {
  const focus = signal("");
  const nodes = new Map<string, ViewRef>();
  const actions = (entry: Entry): Action[] => entry === builtin || !entry.installed || entry.bundled
    ? ["apply"] : entry.updateAvailable ? ["apply", "update", "remove"] : ["apply", "remove"];
  const key = (entry: Entry, action: Action) => (action === "apply" ? "" : action + "-") + entry.id;
  let initial = true;
  let live = true;
  cleanup(() => { live = false; });
  function move(direction: string) {
    const rows = [builtin, ...entries()].map(e => actions(e)
      .filter(a => a !== "apply" || e.id !== active()).map(a => key(e, a)))
      .filter(row => row.length);
    const row = rows.findIndex(ids => ids.includes(focus()));
    if (row < 0) return;
    const ids = rows[row]!;
    const next = direction === "ArrowUp" ? rows[row - 1]?.[0] :
      direction === "ArrowDown" ? rows[row + 1]?.[0] :
      ids[ids.indexOf(focus()) + (direction === "ArrowLeft" ? -1 : 1)];
    if (next) nodes.get(next)?.focus();
  }
  async function press(entry: Entry, action: Action) {
    const before = focus();
    if (await change(entry, action) === false) return;
    // A successful operation can disable or unmount the focused button.
    // Prefer a non-destructive action on this row, or Built-in after Apply.
    if (!live || (focus() && focus() !== before)) return;
    const target = entry.id !== active() ? entry.id :
      entry === builtin ? entries()[0]?.id : builtin.id;
    if (target) nodes.get(target)?.focus();
  }
  function button(entry: Entry, action: Action) {
    const id = key(entry, action);
    const main = action === "apply";
    const selected = () => main && active() === entry.id;
    const focused = () => focus() === id;
    const label = () => action === "remove" ? "Remove" : action === "update" ? "Update" :
      selected() ? "Active" : busy() === entry.id ? "Working…" :
      entry.installed ? "Apply" : "Download & apply";
    const details = entry === builtin ? "Restore the original Patina interface" :
      "Guide, movies, shows and recordings";
    return <View accessible role="button" testID={"gallery-" + id}
      ref={node => {
        if (!node) return;
        nodes.set(id, node);
        if (initial && main && !selected()) {
          initial = false;
          node.focus();
        }
      }}
      focusable={!selected()} onFocus={() => focus.set(id)}
      onBlur={() => { if (focused()) focus.set(""); }}
      accessibilityLabel={main ? entry.title + " · " + details + " · " + label() :
        label() + " " + entry.title + (action === "remove" && active() === entry.id ? " and restore Built-in" : "")}
      accessibilityState={{selected:selected(), busy:busy() === entry.id}}
      disabled={selected() || !!busy()} onPress={() => void press(entry, action)}
      style={{flex:main ? 1 : undefined, minHeight:48, justifyContent:"center", gap:2,
        paddingHorizontal:10, paddingVertical:6, borderRadius:8,
        backgroundColor:focused() ? colors.focusedCell : colors.restingBg}}>
      {main ? <View style={{flexDirection:"row",alignItems:"center",gap:12}}>
        <Text style={{fontSize:17,fontWeight:"600",color:focused()?colors.focusedText:colors.brightText}}>
          {entry.title}
        </Text>
        {() => windowSize().width >= 700 ?
          <Text style={{fontSize:13,color:focused()?colors.focusedSecondary:colors.secondaryText}}>
            {details}
          </Text> : null}
      </View> : null}
      <Text style={{fontSize:14,fontWeight:"600",color:focused()?colors.focusedText:
        action === "remove" ? colors.error : colors.focusedCell}}>{label()}</Text>
    </View>;
  }
  function row(entry: Entry) {
    return <View style={{flexDirection:"row", gap:6}}>
      {actions(entry).map(action => button(entry,action))}
    </View>;
  }
  return <View style={{flex:1,gap:10}} testID="guide-gallery"
    captureKeys={["left","right","up","down"]}
    onKeyDown={e => { if (e.key.startsWith("Arrow")) move(e.key); }}>
    <Text style={{fontSize:20,fontWeight:"700",color:colors.brightText}}>Guide plugins</Text>
    <Text style={{fontSize:13,color:colors.secondaryText}}>Trusted plugins run with app access.</Text>
    <Text style={{fontSize:14,color:colors.secondaryText}}>
      {status() || "Choose a verified Patina guide."}
    </Text>
    {row(builtin)}
    <Scroll style={{flex:1,minHeight:0}} contentStyle={{gap:6}}>
      {entries().map(row)}
    </Scroll>
  </View>;
}
