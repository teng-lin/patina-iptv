import { readFile, writeFile } from "fs/promises";
import { open, test, type App } from "nsh/test";
import { cycles, output, pageKib, steps } from "./config";

type Report = {
  moves: number; tunes: number; refused: number; opens: number; retries: number; segments: number; resumes: number;
  loads: number; lastLoaded: string; failedDraws: number;
  focus: number; channel: number; state: string; playerMounts: number; guideMounts: number; alive: number; held: boolean;
};
function check(ok: boolean, code: string, detail: unknown): asserts ok {
  if (!ok) throw new Error(`ENDURANCE ${code}: ${JSON.stringify(detail)}`);
}
const name = (n: number) => "Studio " + String(n + 1).padStart(3, "0");
const guides = ["cinema", "uhf"];

test("endurance", async () => {
  const app: App = await open("./App.tsx", { platform: "linux", width: 1280, height: 1500, clock: { time: 0 } });
  const press = (id: string) => app.press("id:" + id);
  const report = async (): Promise<Report> => {
    await press("read");
    return JSON.parse(app.texts().find((t) => t.startsWith("report "))!.slice(7));
  };
  // The guide on screen, by its own root. Exactly one may be mounted.
  const shown = (id: string, code: string) => {
    const drawn = Object.fromEntries(guides.map((guide) => [guide, app.count(`id:${guide}-guide`)]));
    check(guides.every((guide) => drawn[guide] === (guide === id ? 1 : 0)), code, { expected: id, drawn });
    check(app.count(`id:gallery-${id} >> text:Active`) === 1, code, { expected: id, gallery: "not active" });
  };
  await app.waitFor("id:cinema-guide");
  shown("cinema", "start");
  let current = "cinema";
  let focus = 0;
  const samples: unknown[] = [];

  for (let cycle = 1; cycle <= cycles; cycle++) {
    const before = await report();
    const opsBefore = app.workCounts().ops;

    // Down, then back up. Keys reach the model. The guide must show every step.
    for (let i = 0; i < 2 * steps; i++) {
      const down = i < steps;
      await app.keyboard.press(down ? "down" : "up");
      focus += down ? 1 : -1;
      check(app.count(`id:${current}-guide >> text:${name(focus)}`) > 0, "navigation", { cycle, i, expected: name(focus) });
    }
    const navigationOps = app.workCounts().ops - opsBefore;
    let now = await report();
    check(now.focus === focus && now.moves === before.moves + 2 * steps, "navigation", { cycle, focus, now });

    // Hold a command this guide offered, then swap to the other guide.
    await press("hold");
    check((await report()).held, "stale-command", "nothing was held");
    const other = current === "cinema" ? "uhf" : "cinema";
    await press("gallery-" + other);
    shown(other, "swap");
    current = other;
    const swapped = await report();
    await press("replay-guide");
    now = await report();
    check(now.tunes === swapped.tunes && now.refused === swapped.refused, "stale-command", { cycle, swapped, now });

    // A guide that throws, one with the wrong API and one that never loads.
    for (const bad of ["broken", "refused", "offline"]) {
      await press(bad);
      await press("gallery-" + (current === "cinema" ? "uhf" : "cinema"));
      if (bad === "broken") await app.waitFor("text:Guide could not display. Previous guide restored.");
      const attempted = await report();
      check(attempted.loads === now.loads + 1 && attempted.lastLoaded === bad
        && (attempted.failedDraws > now.failedDraws) === (bad === "broken"),
        "fault-entry", { cycle, bad, before: now, attempted });
      shown(current, "rollback");
      now = attempted;
    }

    // The restored guide still works: its own row tunes exactly once.
    const row = (cycle % 3) + 1;
    const beforeTune = await report();
    await press(`${current}-guide-${row}`);
    now = await report();
    check(now.tunes === beforeTune.tunes + 1 && now.opens === beforeTune.opens + 1, "tune", { cycle, row, beforeTune, now });
    focus = now.focus;

    // Interrupt playback. A stall heals on its connection, a drop needs one retry.
    await press("resume");
    await app.clock!.runFor(2000);
    const steady = await report();
    check(steady.segments >= now.segments + 2 && steady.resumes === now.resumes + 1, "playback", { cycle, now, steady });
    const drop = cycle % 2 === 0;
    await press(drop ? "drop" : "stall");
    await app.clock!.runFor(3000);
    const cut = await report();
    check(cut.segments === steady.segments && cut.state === (drop ? "failed" : "waiting"), "interruption", { cycle, steady, cut });
    await press("replay-resume");
    check((await report()).resumes === steady.resumes, "stale-command", { cycle, resume: "ran after the interruption" });
    // Swapping guides must leave the interruption, and its retry, alone.
    const during = current === "cinema" ? "uhf" : "cinema";
    await press("gallery-" + during);
    shown(during, "swap");
    current = during;
    if (drop) await press("player-retry");
    else await press("heal");
    await app.clock!.runFor(2000);
    now = await report();
    check(now.state === "playing" && now.segments >= cut.segments + 2, "recovery", { cycle, drop, cut, now });
    check(now.opens === cut.opens + (drop ? 1 : 0) && now.retries === cut.retries + (drop ? 1 : 0), "recovery-opens", { cycle, drop, cut, now });
    if (drop) {
      await press("replay-retry");
      const replayed = await report();
      check(replayed.opens === now.opens && replayed.refused === now.refused + 1, "stale-command", { cycle, now, replayed });
    }
    // One player for the whole run, whatever the guides did.
    check(now.playerMounts === 1, "player-identity", { cycle, playerMounts: now.playerMounts });

    // Return to the top so that every cycle starts from the same frame.
    while (focus > 0) { await app.keyboard.press("up"); focus--; }
    const [, resident] = (await readFile("/proc/self/statm", "utf8")).split(" ");
    const end = await report();
    samples.push({ cycle, rssKib: Number(resident) * pageKib, alive: end.alive, guideMounts: end.guideMounts, navigationOps });
    await writeFile(output, samples.map((s) => JSON.stringify(s)).join("\n") + "\n");
  }
}, 3_600_000);
