import { open, test } from "nsh/test";

function check(ok: boolean, code: string, detail: unknown): asserts ok {
  if (!ok) throw new Error(`ENDURANCE ${code}: ${JSON.stringify(detail)}`);
}
const guides = ["cinema", "uhf"];
const kept: Record<string, string> = {
  broken: "failed to draw, previous view restored",
  refused: "not API 5, view kept",
  offline: "failed to start, view kept",
};

test("reload budget", async () => {
  const app = await open("./Reload.tsx", { platform: "linux", width: 1280, height: 1000, clock: { time: 0 } });
  await app.waitFor("id:cinema-guide");
  const budget = Number(app.texts()[1]);
  check(budget > 0, "reload-budget", { budget });
  let current = "cinema";
  // Every swap is followed by each kind of bad build, up to the last one.
  const order = ["uhf", "broken", "refused", "offline", "cinema", "broken", "refused", "offline"];
  for (let build = 1; build <= budget; build++) {
    const id = order[(build - 1) % order.length]!;
    check(app.shows("asked " + build), "reload-budget", { build, texts: app.texts().slice(0, 4) });
    await app.press("id:offer-" + id);
    if (!kept[id]) current = id;
    const drawn = Object.fromEntries(guides.map((guide) => [guide, app.count(`id:${guide}-guide`)]));
    const code = kept[id] ? "rollback" : "swap";
    check(guides.every((guide) => drawn[guide] === (guide === current ? 1 : 0)), code,
      { build, id, expected: current, drawn });
    check(app.shows("Player 1"), "player-identity", { build });
    // The last build's own report is replaced at once by the end of the budget.
    const outcome = build === budget ? "was the last reload, restart to continue" : kept[id] ?? "applied";
    check(app.shows(`last ${build} ${outcome}`), "reload-report", { build, id, outcome, texts: app.texts().slice(0, 4) });
  }
  // Spent. Another build changes nothing.
  await app.press("id:offer-" + (current === "cinema" ? "uhf" : "cinema"));
  check(app.count(`id:${current}-guide`) === 1 && app.shows("asked " + budget), "reload-budget", { current });
}, 60_000);
