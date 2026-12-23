import { expect, open, test } from "nsh/test";

function parseNum(texts: string[], prefix: string): number {
  const line = texts.find((t) => t.startsWith(prefix));
  if (!line) throw new Error(`missing ${prefix} in ${JSON.stringify(texts)}`);
  return Number(line.slice(prefix.length));
}

test("10k rows mount bounded nodes, avoid full scan, and reveal deep focus with edge delivery", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:virtual-row-ch-0");
  await app.press("id:btn-stats");

  const initialTexts = app.texts();
  const mounted = parseNum(initialTexts, "mounted:");
  const reads = parseNum(initialTexts, "reads:");
  expect(mounted).toBeGreaterThan(0);
  expect(mounted).toBeLessThan(60);
  expect(reads).toBeLessThan(400);

  // Reveal row 5,000 via focusIndex change
  await app.press("id:btn-focus-5000");
  await app.waitFor("id:virtual-row-ch-5000");
  await app.press("id:virtual-row-ch-5000 >> id:virtual-row-select");
  expect(app.texts()).toContain("selected:ch-5000:v1");
  await app.press("id:btn-stats");
  const midMounted = parseNum(app.texts(), "mounted:");
  expect(midMounted).toBeLessThan(60);

  // Reveal row 9,995 near end edge -> end edge delivery fires
  await app.press("id:btn-focus-9995");
  await app.waitFor("id:virtual-row-ch-9995");
  await app.press("id:virtual-row-ch-9995 >> id:virtual-row-select");
  expect(app.texts()).toContain("selected:ch-9995:v1");

  // Jump back near start edge -> start edge delivery fires
  await app.press("id:btn-focus-2");
  await app.waitFor("id:virtual-row-ch-2");
  await app.press("id:btn-stats");
  const edgesLine = app.texts().find((t) => t.startsWith("edges:")) ?? "";
  const [startEdges, endEdges] = edgesLine.slice("edges:".length).split("/").map(Number);
  expect(endEdges).toBeGreaterThan(0);
  expect(startEdges).toBeGreaterThan(0);
});

test("per-offer replacement, retirement, cover suppression, empty state, and Guide adapter", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("id:virtual-row-ch-0");

  // Initial v1 offer fires
  await app.press("id:virtual-row-ch-0 >> id:virtual-row-select");
  expect(app.texts()).toContain("selected:ch-0:v1");

  // Replace offer with v2 (same key/position, new command identity)
  await app.press("id:btn-replace-offer");
  await app.press("id:virtual-row-ch-0 >> id:virtual-row-select");
  expect(app.texts()).toContain("selected:ch-0:v2");

  // Retire offer -> negative control: button is disabled and pressing throws without firing
  await app.press("id:btn-retire-offer");
  await app.press("id:btn-replace-offer"); // bump to v3 while retired
  let retiredRejected = false;
  try {
    await app.press("id:virtual-row-ch-0 >> id:virtual-row-select");
  } catch (err) {
    retiredRejected = String(err).includes("disabled");
  }
  expect(retiredRejected).toBe(true);
  expect(app.texts()).toContain("selected:ch-0:v2");

  // Restore offer, then cover -> negative control: button disabled under cover
  await app.press("id:btn-retire-offer");
  await app.press("id:btn-toggle-cover");
  let coveredRejected = false;
  try {
    await app.press("id:virtual-row-ch-0 >> id:virtual-row-select");
  } catch (err) {
    coveredRejected = String(err).includes("disabled");
  }
  expect(coveredRejected).toBe(true);
  expect(app.texts()).toContain("selected:ch-0:v2");

  // Uncover -> live v3 offer fires
  await app.press("id:btn-toggle-cover");
  await app.press("id:virtual-row-ch-0 >> id:virtual-row-select");
  expect(app.texts()).toContain("selected:ch-0:v3");

  // Empty state renders cleanly
  await app.press("id:btn-empty");
  await app.waitFor("id:vguide-empty");
  expect(app.texts()).toContain("No virtual channels");

  // Mounting a 9-row Guide via virtualSourceFromGuide must NOT trigger rowsUp/rowsDown on layout
  await app.press("id:btn-test-adapter");
  await app.waitFor("id:virtual-row-adapter-0");
  await app.press("id:virtual-row-adapter-0 >> id:virtual-row-select");
  expect(app.texts()).toContain("selected:adapter-0");
  const edgesLine = app.texts().find((t) => t.startsWith("edges:")) ?? "";
  expect(edgesLine.endsWith("/0")).toBe(true);
});
