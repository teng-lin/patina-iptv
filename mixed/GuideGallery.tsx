import { cleanup, effect, signal, Storage, untracked, Scroll, Text, View, windowSize, type ViewRef } from "nsh";
import { PATINA_THEME as colors } from "./settingsTheme";
import { newsAvailable, newsEnabled, setNews } from "./NewsSetting";
import type { Hooks } from "./PluginReload";

type Entry = Readonly<{
  id: string;
  title: string;
  installed: boolean;
  updateAvailable?: boolean;
  bundled?: boolean;
  rollbackAvailable?: boolean;
  installedVersion?: string;
  previousVersion?: string;
  version?: string;
}>;
type Action = "apply" | "update" | "rollback" | "remove" | "check";
type Index = { entries: Entry[]; release?: string };
const visible = (index: Index) => index.entries.filter(e => e.id === "cinema" || e.id === "uhf");
type Install = (module: unknown, hooks?: Hooks) => void;
type Load = (id: string, local?: boolean) => Promise<unknown>;
const key = "patina.guide-gallery.v1";
const startsKey = "patina.guide-starts.v1";
/** Automatic starts a bundled guide may leave undrawn before it is paused. */
const STARTS = 2;
const builtin = { id: "builtin", title: "Built-in", installed: true };
const entries = signal<readonly Entry[]>([]);
const canCheck = signal(false);
const active = signal(builtin.id);
const busy = signal("");
const status = signal("");
/** What last happened to a choice, for the host to put into words. */
const notice = signal("");
const say = (text: string, code = "") => { status.set(text); notice.set(code); };
let request = 0;
let change: (entry: Entry, action?: Action, startup?: boolean) => Promise<false | void>;
/** The developer gallery or the News switch, behind the Plugins button. */
export const galleryShown = () => available() && !bundled();
export const available = () => entries().length > 0 || newsAvailable();
/** Every guide on offer ships inside the app. Settings then shows them as its
 * Layout row. The gallery below serves only the developer and News builds. */
const bundled = () => entries().length > 0 && entries().every(e => e.bundled);

/** The layout in use, while the host may offer a choice. */
export const layoutInUse = () => bundled() ? active() : undefined;
export const layoutNotice = () => notice();

/** Applies each new pick from the host's Layout row. Mount it at the root,
 * because a Settings editor replaces the pages. */
export function followLayoutChoice(read: () => Readonly<{ layoutRequest: number; layoutChoice: string }>) {
  let seen = 0;
  effect(() => {
    const { layoutRequest, layoutChoice } = read();
    // The latest pick waits for the one in progress. A closed Settings sends 0.
    if (!bundled() || busy() || !layoutRequest || layoutRequest === seen) return;
    seen = layoutRequest;
    const entry = [builtin, ...entries()].find(e => e.id === layoutChoice);
    if (entry) untracked(() => { void change(entry); });
  });
}

// Desktop imports are host commands. Bundled guides use static imports only.
// The host owns the catalog, network, integrity checks and private cache.
export async function startGallery(load: Load, install: Install) {
  const index = await load("index") as Index;
  if (!Array.isArray(index.entries)) return;
  canCheck.set(!!index.release && visible(index).length > 0);
  // NSH caches successful imports by name. A repeated operation must reach the host.
  const command = (id: string, local = false) => load(id + "-" + ++request, local);
  type Choice = { id: string; module: unknown; previous?: boolean };
  // A live module may survive replacement on disk. Never save its ID if
  // restoring that ID would load a different build.
  const current = (id: string) => entries().find(e => e.id === id);
  function restorable(choice: Choice) {
    const entry = current(choice.id);
    return entry && !!entry.updateAvailable === !!choice.previous ? choice.id : builtin.id;
  }
  async function refresh() {
    entries.set(visible(await command("index") as Index));
  }
  // A guide that stops the app before it draws must not stop every launch. The
  // count is saved before any of its code runs. A new build starts again at 0.
  async function countStart(entry: Entry) {
    const build = entry.id + ":" + (entry.version ?? "") + ":";
    const last = await Storage.getItem(startsKey);
    const starts = last?.startsWith(build) ? Number(last.slice(build.length)) : 0;
    if (!(starts < STARTS)) return false;
    await Storage.setItem(startsKey, build + (starts + 1));
    return true;
  }
  let counted = false;
  const repairs = new Set<string>();
  const original: Choice = { id: builtin.id, module: {api: 0} };
  let confirmed = original;
  let rollback = original;
  let revision = {};
  let write = Promise.resolve();
  const remember = (id: string, owner?: object) => {
    const pending: Promise<void> = write.then(() => {
      // A later draw can fail before the first draw's queued save runs.
      if (!owner || owner === revision) return Storage.setItem(key, id);
    }).catch(() => {
      if (write === pending) say("Could not save this choice for next time.", "unsaved");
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
      remember(restorable(choice), mine);
      if (counted) {
        counted = false;
        void Storage.removeItem(startsKey).catch(() => {});
      }
      if (restoring) void load("ready").catch(() => {});
    };
    const failed = () => {
      if (revision !== mine) return;
      if (!choice.previous && current(choice.id)?.rollbackAvailable) repairs.add(choice.id);
      confirmed = rollback;
      try {
        apply(rollback, original);
      } catch {
        apply(original, original);
      }
      remember(restorable(confirmed));
      say("Guide could not display. Previous guide restored.", "failed:" + choice.id);
      if (!busy()) void finish();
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
  function mark(entry: Entry, fields: Partial<Entry>) {
    entries.set(entries().map(e => e === entry ? {...e, ...fields} : e));
  }
  async function rollBack(entry: Entry) {
    const module = await command("rollback-" + entry.id);
    if ((module as {api?: number})?.api !== 5) throw Error("Invalid rollback");
    mark(entry, {updateAvailable:true, rollbackAvailable:false, installedVersion:entry.previousVersion});
    await refresh().catch(() => {});
    return module;
  }
  // Render errors can arrive synchronously inside install or while another
  // command is pending. Respect a completed removal and serialize cache writes.
  async function finish() {
    for (const id of repairs) {
      repairs.delete(id);
      const entry = current(id);
      if (!entry?.rollbackAvailable) continue;
      busy.set(entry.id);
      // A syntax error can reject the import after publication, before
      // change() has a module to validate. Do not relaunch that build.
      if (confirmed.id === entry.id || (saved === entry.id && confirmed === original))
        remember(original.id);
      try {
        await rollBack(entry);
        if (confirmed.id === entry.id) remember(restorable(confirmed));
        say(entry.title + " update failed. Previous version restored.");
      } catch {
        say(entry.title + " update failed. Could not restore the previous file.");
      }
    }
    busy.set("");
  }
  change = async (entry, action = "apply", startup = false): Promise<false | void> => {
    if (busy() || (entry !== builtin && !entries().includes(entry))) return false;
    if (action === "apply" && active() === entry.id) {
      // Keeping the layout on screen also ends the wait for a paused one.
      if (notice().startsWith("paused:")) {
        remember(entry.id);
        say("");
      }
      return false;
    }
    if (action === "check") {
      if (!canCheck() || entry !== builtin) return false;
      busy.set("check");
      say("Checking for updates…");
      try {
        const checked = visible(await command("check") as Index);
        entries.set(checked);
        say(checked.some(e => e.updateAvailable) ? "Updates available." : "No updates available.");
      } catch {
        say("Could not check for updates. Try again.");
      } finally {
        await finish();
      }
      return;
    }
    if (action !== "apply" && (!entry.installed || entry.bundled || entry === builtin)) return false;
    if (action === "update" && !entry.updateAvailable) return false;
    if (action === "rollback" && !entry.rollbackAvailable) return false;
    busy.set(entry.id);
    say(action === "rollback" ? "Restoring previous version…" :
      action === "remove" ? "Removing guide…" :
      action === "update" ? "Updating guide…" :
      entry.installed ? "Applying guide…" : "Downloading and verifying guide…", "busy:" + entry.id);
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
        mark(entry, {installed:false, installedVersion:undefined, rollbackAvailable:false, updateAvailable:false});
        say(entry.title + " removed.");
        return;
      }
      const restoring = startup && !entry.bundled;
      if (entry.bundled) {
        if (startup && !await countStart(entry)) {
          say(entry.title + " startup paused. Choose Apply to try again.", "paused:" + entry.id);
          return;
        }
        counted = true;
      }
      const module = entry === builtin ? original.module :
        entry.bundled ? await load(entry.id, true) :
        action === "rollback" ? await rollBack(entry) :
        action === "update" ? await command("update-" + entry.id) :
        restoring ? await command("restore-" + entry.id) :
        await command(entry.id, entry.installed);
      loaded = true;
      if (restoring && (module as {paused?: boolean})?.paused === true) {
        say(entry.title + " startup paused. Choose Apply to try again.", "paused:" + entry.id);
        return;
      }
      if (action === "update") {
        mark(entry, {updateAvailable:false, rollbackAvailable:true,
          previousVersion:entry.installedVersion, installedVersion:entry.version});
      }
      const replacing = action === "update" || action === "rollback";
      if (replacing && (confirmed.id === entry.id || (saved === entry.id && confirmed === original)))
        remember(original.id);
      if (entry !== builtin && (module as {api?: number})?.api !== 5) throw Error("Invalid guide");
      if (replacing && active() !== entry.id) {
        say(entry.title + (action === "update" ? " updated." : " rolled back."));
        return;
      }
      const choice = entry === builtin ? original :
        {id:entry.id, module, previous:!!current(entry.id)?.updateAvailable};
      const fallback = action === "rollback" && confirmed.id === entry.id ? original : confirmed;
      if (!apply(choice, fallback, restoring)) return;
      if (!entry.installed) mark(entry, {installed:true, installedVersion:entry.version});
      say(entry.title + " is active. Close Settings to view it.");
    } catch {
      // A failed import can follow successful publication. Check the local
      // pins before deciding whether to undo an update.
      if (action === "update" || (action === "apply" && entry.rollbackAvailable)) {
        if (!loaded) await refresh().catch(() => {});
        if (current(entry.id)?.rollbackAvailable) repairs.add(entry.id);
      } else if (!loaded && action === "apply" && entry.installed && !entry.bundled) {
        mark(entry, {installed:false, updateAvailable:false, installedVersion:undefined});
      }
      say(action === "remove" ? "Could not remove the guide. Try again." :
        action === "rollback" ? "Could not roll back the guide. Try again." :
        action === "update" ? "Could not update the guide. Try again." :
        "Could not load the verified guide. Check your connection and try again.", "unavailable:" + entry.id);
    } finally {
      await finish();
    }
  };
  const saved = await Storage.getItem(key).catch(() => null);
  const rows = visible(index);
  const restore = rows.find(e => e.installed && e.id === saved);
  entries.set(rows);
  if (restore) await change(restore, "apply", true);
}

export function Gallery() {
  const focus = signal("");
  type Preview = { entry: Entry; action: Action; activeId: string };
  const preview = signal<Preview | null>(null);
  const nodes = new Map<string, ViewRef>();
  const actions = (entry: Entry): Action[] => entry === builtin || !entry.installed || entry.bundled
    ? ["apply"] : entry.updateAvailable ? ["apply", "update", "remove"] :
      entry.rollbackAvailable ? ["apply", "rollback", "remove"] : ["apply", "remove"];
  const key = (entry: Entry, action: Action) => action === "check" ? "check" :
    (action === "apply" ? "" : action + "-") + entry.id;
  let initial = true;
  let live = true;
  cleanup(() => { live = false; });
  // A late display failure can restore the focused guide outside press().
  let previous = active();
  effect(() => {
    const current = active();
    if (current !== previous && !busy() && focus() === current) {
      nodes.get(previous)?.focus();
    }
    previous = current;
  });
  function move(direction: string) {
    const rows = [builtin, ...entries()].map(e => actions(e)
      .filter(a => a !== "apply" || e.id !== active()).map(a => key(e, a)))
      .filter(row => row.length);
    if (newsAvailable()) rows.push(["news-rail"]);
    if (canCheck()) rows.unshift(["check"]);
    if (preview()) rows.splice(0, rows.length, ["cancel", "confirm"]);
    const row = rows.findIndex(ids => ids.includes(focus()));
    if (row < 0) return;
    const ids = rows[row]!;
    const next = direction === "ArrowUp" ? rows[row - 1]?.[0] :
      direction === "ArrowDown" ? rows[row + 1]?.[0] :
      ids[ids.indexOf(focus()) + (direction === "ArrowLeft" ? -1 : 1)];
    if (next) nodes.get(next)?.focus();
  }
  function choose(entry: Entry, action: Action) {
    if (busy()) return;
    if (action === "check" || (action === "apply" && entry.installed)) void press(entry, action);
    else preview.set({entry, action, activeId:active()});
  }
  async function press(entry: Entry, action: Action) {
    const before = focus();
    const previousGuide = active();
    if (await change(entry, action) === false) return;
    // A successful operation can disable or unmount the focused button.
    // Prefer a non-destructive action on this row, or Built-in after Apply.
    if (!live || (focus() && focus() !== before)) return;
    const target = action === "check" ? key(entry,action) : entry.id !== active() ? entry.id :
      entry === builtin ? (entries().find(e => e.id === previousGuide) ?? entries()[0])?.id : builtin.id;
    if (target) nodes.get(target)?.focus();
  }
  const installedVersion = (entry: Entry) =>
    entry.installedVersion || (entry.updateAvailable ? "previous build" : "current build");
  function button(entry: Entry, action: Action) {
    const id = key(entry, action);
    const main = action === "apply";
    const selected = () => main && active() === entry.id;
    const focused = () => focus() === id;
    const label = () => action === "check" ? "Check for updates" :
      action === "rollback" ? "Roll back" : action === "remove" ? "Remove" : action === "update" ? "Update" :
      selected() ? "Active" : busy() === entry.id ? "Working…" :
      entry.installed ? "Apply" : "Download & apply";
    const details = entry === builtin ? "Restore the original Patina interface" :
      entry.bundled ? "Included with the app" :
      entry.installed ? "Installed · " + installedVersion(entry) :
      "Available · " + (entry.version || "current build");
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
      accessibilityLabel={action === "check" ? label() : main ? entry.title + " · " + details + " · " + label() :
        label() + " " + entry.title + (action === "remove" && active() === entry.id ? " and restore Built-in" : "")}
      accessibilityState={{selected:selected(), busy:busy() === (action === "check" ? "check" : entry.id)}}
      disabled={selected() || !!busy()} onPress={() => choose(entry, action)}
      style={{flex:main ? 1 : undefined, minHeight:48, justifyContent:"center", gap:2,
        paddingHorizontal:10, paddingVertical:6, borderRadius:8,
        backgroundColor:focused() ? colors.focusedCell : colors.restingBg}}>
      {main ? <View style={{flexDirection:windowSize().width >= 700 ? "row" : "column",gap:windowSize().width >= 700 ? 12 : 2}}>
        <Text style={{fontSize:17,fontWeight:"600",color:focused()?colors.focusedText:colors.brightText}}>
          {entry.title}
        </Text>
        {() => entry !== builtin || windowSize().width >= 700 ?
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
  function review(item: Preview) {
    const {entry, action, activeId} = item;
    const from = installedVersion(entry);
    const message = action === "remove" ? "Remove " + entry.title + " " + from +
      (activeId === entry.id ? " and restore Built-in?" : "?") :
      action === "apply" ? "Download and apply " + entry.title + " " + (entry.version || "current build") + "?" :
      (action === "update" ? "Update " : "Roll back ") + entry.title + " from " + from + " to " +
        (action === "update" ? entry.version || "current build" : entry.previousVersion || "previous build") + "?";
    function option(id: string, title: string) {
      const focused = () => focus() === id;
      return <View accessible role="button" testID={"gallery-" + id}
        ref={node => {
          if (!node) return;
          nodes.set(id,node);
          if (id === "cancel") node.focus();
        }}
        focusable onFocus={() => focus.set(id)}
        onBlur={() => { if (focused()) focus.set(""); }}
        accessibilityLabel={title + " · " + message}
        onPress={() => {
          if (preview() !== item) return;
          preview.set(null);
          if (id === "cancel") nodes.get(key(entry, action))?.focus();
          else if (activeId === active() && entries().includes(entry)) void press(entry,action);
          else status.set("The guide changed. Review your choice again.");
        }}
        style={{flex:1,minHeight:48,borderRadius:8,justifyContent:"center",alignItems:"center",
          backgroundColor:focused() ? colors.focusedCell : colors.restingBg}}>
        <Text style={{fontSize:16,fontWeight:"600",color:focused() ? colors.focusedText :
          id === "confirm" && action === "remove" ? colors.error : colors.brightText}}>{title}</Text>
      </View>;
    }
    return <View style={{gap:12}}>
      <Text style={{fontSize:17,color:colors.brightText}}>{message}</Text>
      <Text style={{fontSize:14,color:colors.secondaryText}}>
        {action === "remove" ? "All saved versions of this guide will be deleted." :
          action === "apply" || activeId === entry.id ? "Close Settings to see the guide after it loads." :
          "Your active guide will stay the same."}
      </Text>
      <View style={{flexDirection:"row",gap:8}}>{option("cancel","Cancel")}{option("confirm","Confirm")}</View>
    </View>;
  }
  // This is a rail preference. It never issues a gallery command.
  const newsError = signal(false);
  let newsWrite = 0;
  function toggleNews() {
    const mine = ++newsWrite;
    newsError.set(false);
    void setNews(!newsEnabled()).catch(() => {
      if (live && mine === newsWrite) newsError.set(true);
    });
  }
  function newsSwitch() {
    const id = "news-rail";
    const focused = () => focus() === id;
    return <View testID={id} accessible role="switch" focusable
      accessibilityLabel="News in the rail" accessibilityState={{checked:newsEnabled()}}
      ref={node => {
        if (!node) return;
        nodes.set(id,node);
        if (initial && !entries().length) {
          initial = false;
          node.focus();
        }
      }}
      onFocus={() => focus.set(id)} onBlur={() => { if (focused()) focus.set(""); }}
      onPress={toggleNews}
      style={{flexDirection:"row",alignItems:"center",justifyContent:"space-between",
        minHeight:48,paddingHorizontal:10,borderRadius:8,
        backgroundColor:focused() ? colors.focusedCell : colors.restingBg}}>
      <Text style={{fontSize:16,color:focused() ? colors.focusedText : colors.brightText}}>News in the rail</Text>
      <Text style={{fontSize:15,fontWeight:"600",color:focused() ? colors.focusedText : colors.focusedCell}}>
        {newsEnabled() ? "On" : "Off"}
      </Text>
    </View>;
  }
  function list() {
    return <View style={{flex:1,gap:10}}>
      <Text style={{fontSize:14,color:colors.secondaryText}}>
        {status() || "Choose a verified Patina guide."}
      </Text>
      {row(builtin)}
      <Scroll style={{flex:1,minHeight:0}} contentStyle={{gap:6}}>
        {entries().map(row)}
      </Scroll>
    </View>;
  }
  const compact = () => windowSize().height < 500 && windowSize().width >= 700;
  const warning = () => <Text style={{fontSize:13,color:colors.secondaryText}}>
    Trusted plugins run with app access.
  </Text>;
  function preferences() {
    return <View style={{flex:1,gap:6}}>
      {() => entries().length ? list() : null}
      {() => newsAvailable() ? newsSwitch() : null}
      {() => newsError() ? <Text style={{fontSize:14,color:colors.error}}>
        Could not save the News setting. It applies only to this session.
      </Text> : null}
    </View>;
  }
  return <View style={{flex:1,gap:10}} testID="guide-gallery"
    captureKeys={["left","right","up","down"]}
    onKeyDown={e => { if (e.key.startsWith("Arrow")) move(e.key); }}>
    <View style={{flexDirection:"row",flexWrap:"wrap",alignItems:"center",justifyContent:"space-between"}}>
      <Text style={{fontSize:20,fontWeight:"700",color:colors.brightText}}>{entries().length ? "Guide plugins" : "Rail settings"}</Text>
      {() => entries().length && compact() ? warning() : null}
      {() => canCheck() && !preview() ? button(builtin,"check") : null}
    </View>
    {() => entries().length && !compact() ? warning() : null}
    {() => preview() ? review(preview()!) : preferences()}
  </View>;
}
