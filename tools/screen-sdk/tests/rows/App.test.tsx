import { effect, signal } from "nsh";
import { expect, open, test } from "nsh/test";
import { createRetainedRows, recycledKeys, type RowId } from "./patina-sdk/rows";

const page = (top: number, n = 9) =>
  Array.from({ length: n }, (_, i) => "r" + (top + i));

test("recycledKeys: deterministic identity, absent/duplicate fallback, cover retirement, fuzz", () => {
  const assign = recycledKeys();
  expect(assign(page(0))).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  // Slide down by 1: rows r1..r8 keep their view keys; entering r9 takes leaving r0's key (0).
  expect(assign(page(1))).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 0]);
  // Slide back up: r1..r8 keep keys; r0 takes leaving r9's key (0).
  expect(assign(page(0))).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8]);
  // Full jump: all keys remain distinct in [0, 9).
  expect([...assign(page(50))].sort((a, b) => a - b)).toEqual([0, 1, 2, 3, 4, 5, 6, 7, 8]);

  // Absent keys (undefined, null, "") fall back deterministically to positions.
  const anon = recycledKeys();
  for (const empty of [undefined, null, ""] as RowId[]) {
    expect(anon(Array(5).fill(empty))).toEqual([0, 1, 2, 3, 4]);
  }

  // Duplicate keys get no identity and never corrupt surviving unique keys.
  const dup = recycledKeys();
  expect(dup(["a", "b", "c", "d"])).toEqual([0, 1, 2, 3]);
  const withDup = dup(["b", "c", "x", "x"]);
  expect(withDup[0]).toBe(1); // "b" keeps 1
  expect(withDup[1]).toBe(2); // "c" keeps 2
  expect(new Set(withDup).size).toBe(4);

  // Cover retirement clears held identities so next frame starts fresh.
  const cov = recycledKeys();
  expect(cov(["a", "b", "c"])).toEqual([0, 1, 2]);
  expect(cov(["b", "c", "d"])).toEqual([1, 2, 0]);
  expect(cov(["b", "c", "d"], true)).toEqual([0, 1, 2]);
  expect(cov(["b", "c", "d"])).toEqual([0, 1, 2]);

  // Seeded fuzz across random slides, resizes, gaps, and duplicates.
  let seed = 7;
  const rnd = (n: number) => ((seed = (seed * 48271) % 2147483647) % n);
  for (let round = 0; round < 100; round++) {
    const f = recycledKeys();
    let prev = new Map<RowId, number>();
    for (let s = 0; s < 30; s++) {
      const n = 1 + rnd(12);
      const top = rnd(20);
      const ids: RowId[] = page(top, n).map((id) =>
        rnd(8) ? id : (["", undefined, null, "r" + top][rnd(4)] as RowId),
      );
      const keys = f(ids);
      expect(new Set(keys).size).toBe(n);
      expect(keys.every((k) => k >= 0 && k < n)).toBe(true);
      const counts = new Map<RowId, number>();
      for (const id of ids) if (id != null && id !== "") counts.set(id, (counts.get(id) ?? 0) + 1);
      const next = new Map<RowId, number>();
      ids.forEach((id, i) => {
        if (id != null && id !== "" && counts.get(id) === 1) {
          if (prev.has(id) && prev.get(id)! < n) expect(keys[i]).toBe(prev.get(id));
          next.set(id, keys[i]!);
        }
      });
      prev = next;
    }
  }
});

test("createRetainedRows: separates viewKey from offerKey and retires on cover", () => {
  const frame = signal({
    covered: false,
    rows: [
      { id: "c1" as RowId, token: 1 },
      { id: "c2" as RowId, token: 1 },
      { id: "c3" as RowId, token: 1 },
    ],
  });
  const retained = createRetainedRows(() => frame(), {
    id: (r) => r.id,
    offer: (r) => r.token,
  });

  const r0 = retained.rows();
  expect(r0.map((r) => r.viewKey)).toEqual([0, 1, 2]);
  const preOfferMax = Math.max(...r0.map((r) => r.offerKey));

  // Slide by 1: surviving rows keep viewKeys [1, 2], entering row reuses 0; all offerKeys advance.
  frame.set({
    covered: false,
    rows: [
      { id: "c2", token: 2 },
      { id: "c3", token: 2 },
      { id: "c4", token: 2 },
    ],
  });
  const r1 = retained.rows();
  expect(r1.map((r) => r.viewKey)).toEqual([1, 2, 0]);
  expect(r1.every((r) => r.offerKey > preOfferMax)).toBe(true);
  const preCoverMax = Math.max(...r1.map((r) => r.offerKey));

  // Cover retires all rows and clears held visual identities.
  frame.set({ covered: true, rows: frame().rows });
  expect(retained.covered()).toBe(true);
  expect(retained.rows()).toEqual([]);

  // Uncover starts fresh at [0, 1, 2] with strictly higher offerKeys.
  frame.set({ covered: false, rows: frame().rows });
  expect(retained.covered()).toBe(false);
  const r2 = retained.rows();
  expect(r2.map((r) => r.viewKey)).toEqual([0, 1, 2]);
  expect(r2.every((r) => r.offerKey > preCoverMax)).toBe(true);
});

test("createRetainedRows: another row never inherits an offer key", () => {
  const frame = signal({ rows: [{ id: "a", token: 1 }] });
  const retained = createRetainedRows(() => frame(), { id: (r) => r.id, offer: (r) => r.token });
  const first = retained.rows()[0]!;

  // Control: the same row, token and place keep the offer.
  frame.set({ rows: [{ id: "a", token: 1 }] });
  expect(retained.rows()[0]!.offerKey).toBe(first.offerKey);

  // The entering row takes the free view and has the same token and index.
  frame.set({ rows: [{ id: "b", token: 1 }] });
  expect(retained.rows()[0]!.viewKey).toBe(first.viewKey);
  expect(retained.rows()[0]!.offerKey).toBeGreaterThan(first.offerKey);
});

for (const offered of [true, false]) {
  test(`createRetainedRows: reset retires published offers ${offered ? "with" : "without"} a token`, () => {
    const retained = createRetainedRows(() => ({ rows: [{ id: "a", token: 1 }] }), {
      id: (r) => r.id,
      offer: offered ? (r) => r.token : undefined,
    });
    const seen: number[] = [];
    effect(() => { seen.push(retained.rows()[0]!.offerKey); });
    const before = retained.rows()[0]!.offerKey;

    // No new frame arrives. The reader still has to drop the old offer.
    retained.reset();
    const after = retained.rows()[0]!.offerKey;
    expect(after).toBeGreaterThan(before);
    expect(seen).toEqual([before, after]);
  });
}

test("focus updates keep visual rows mounted with zero remounts", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:page-recycled");
  expect(app.texts()).toContain("mounts:9");
  expect(app.texts().some((t) => t.startsWith("Program 43 ") && t.endsWith("[focused]"))).toBe(true);

  await app.press("id:focus-down");
  expect(app.texts()).toContain("mounts:9");
  expect(app.texts().some((t) => t.startsWith("Program 44 ") && t.endsWith("[focused]"))).toBe(true);

  await app.press("id:focus-up");
  expect(app.texts()).toContain("mounts:9");
  expect(app.texts().some((t) => t.startsWith("Program 43 ") && t.endsWith("[focused]"))).toBe(true);
});

test("sliding reuses visual rows and does fewer text updates than position keys", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:page-recycled");
  expect(app.texts()).toContain("mounts:9");

  // Recycled identity mode: 1-row slide keeps all 9 visual row views mounted.
  const recBefore = app.workCounts();
  await app.press("id:slide-down");
  const recAfter = app.workCounts();
  expect(app.texts()).toContain("mounts:9");
  expect(app.texts()).toContain("Channel 49");
  const recOps = recAfter.ops - recBefore.ops;

  // Position-keyed baseline (no ids): 1-row slide rewrites every row's text.
  await app.press("id:mode-index");
  await app.waitFor("id:page-index");
  expect(app.texts()).toContain("mounts:9");
  const idxBefore = app.workCounts();
  await app.press("id:slide-down");
  const idxAfter = app.workCounts();
  const idxOps = idxAfter.ops - idxBefore.ops;

  // Recycled identity emits strictly fewer render ops than position keys on a 1-row slide.
  expect(recOps).toBeLessThan(idxOps);

  // Anonymous and duplicate id modes also keep all 9 visual rows mounted on slide.
  await app.press("id:mode-anonymous");
  await app.waitFor("id:page-anonymous");
  await app.press("id:slide-down");
  expect(app.texts()).toContain("mounts:9");
  expect(app.texts()).toContain("Channel 49");

  await app.press("id:mode-duplicate");
  await app.waitFor("id:page-duplicate");
  await app.press("id:slide-down");
  expect(app.texts()).toContain("mounts:9");
  expect(app.texts()).toContain("Channel 49");
});

test("cover retirement unmounts targets and uncovers with fresh working offers", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:page-recycled");
  expect(app.count("id:hit-3")).toBe(1);

  await app.press("id:cover-on");
  expect(app.count("id:hit-3")).toBe(0);
  expect(app.count("id:menu-3")).toBe(0);

  await app.press("id:cover-off");
  expect(app.count("id:hit-3")).toBe(1);
  await app.press("id:hit-3");
  expect(app.texts()).toContain("log:select:43@2");
});

test("stale held press is dropped across slide, republish, and cover (and caught by negative control)", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:page-recycled");

  // 0. Unreplaced held press in safe mode fires normally.
  await app.touch([{ id: 10, actions: [{ type: "down", target: "id:hit-3" }] }]);
  await app.touch([{ id: 10, actions: [{ type: "up" }] }]);
  expect(app.texts()).toContain("log:select:43@0");

  // 1. Safe mode: arm 120ms slide, hold row 3 across the slide, release -> MUST drop.
  await app.press("id:mode-recycled");
  await app.waitFor("id:page-recycled");
  await app.press("id:arm-slide");
  await app.touch([{ id: 1, actions: [{ type: "down", target: "id:hit-3" }] }]);
  await app.waitFor("text:Channel 49");
  await app.touch([{ id: 1, actions: [{ type: "up" }] }]);
  expect(app.texts()).toContain("log:idle");

  // Fresh tap on new row 3 works and selects Channel 44@1.
  await app.press("id:hit-3");
  expect(app.texts()).toContain("log:select:44@1");

  // 2. Safe mode: arm 120ms cover, hold menu 3 across cover, release -> MUST drop.
  await app.press("id:mode-recycled");
  await app.waitFor("id:page-recycled");
  await app.press("id:arm-cover");
  await app.touch([{ id: 2, actions: [{ type: "down", target: "id:menu-3" }] }]);
  await app.waitFor("text:rev:1");
  await app.touch([{ id: 2, actions: [{ type: "up" }] }]);
  expect(app.count("id:menu-3")).toBe(0);
  expect(app.texts()).toContain("log:idle");

  // 3. Safe mode: arm 120ms republish, hold hit 3 across republish, release -> MUST drop.
  await app.press("id:mode-recycled");
  await app.waitFor("id:page-recycled");
  await app.press("id:arm-republish");
  await app.touch([{ id: 3, actions: [{ type: "down", target: "id:hit-3" }] }]);
  await app.waitFor("text:rev:1");
  await app.touch([{ id: 3, actions: [{ type: "up" }] }]);
  expect(app.texts()).toContain("log:idle");

  // 4. Negative control (unsafe mode): held press across republish FIRES the newer offer.
  await app.press("id:mode-unsafe");
  await app.waitFor("id:page-unsafe");
  await app.press("id:arm-republish");
  await app.touch([{ id: 4, actions: [{ type: "down", target: "id:hit-3" }] }]);
  await app.waitFor("text:rev:1");
  await app.touch([{ id: 4, actions: [{ type: "up" }] }]);
  expect(app.texts()).toContain("log:select:43@1");
});

test("a page jump with unchanged row tokens presses the row on screen", async () => {
  const app = await open("./App.tsx");
  await app.press("id:mode-token");
  await app.waitFor("id:page-token");
  await app.press("id:page-down");
  expect(app.texts()).toContain("Channel 52");
  await app.press("id:hit-3");
  expect(app.texts()).toContain("log:select:52@1");
});
