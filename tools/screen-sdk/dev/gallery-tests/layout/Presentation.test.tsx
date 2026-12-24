import { expect, test } from "nsh/test";
import { installPresentation, presentation } from "./Presentation";

test("startup installs one complete snapshot and never invokes property getters", () => {
  const original = presentation();
  const entries = Object.entries(original).filter(([key]) => /^(Default|renderDefault)/.test(key));
  expect(entries.length).toBe(52);
  expect(Object.isFrozen(original)).toBe(true);
  expect(Object.getPrototypeOf(original) === null).toBe(true);
  const complete = Object.fromEntries(entries);
  function refused(value: unknown) {
    const before = presentation();
    let rejected = false;
    try { installPresentation(value); } catch { rejected = true; }
    expect(rejected).toBe(true);
    expect(presentation() === before).toBe(true);
  }
  refused(null);
  refused({ ...complete, [Symbol("extra")]: true });
  refused(Object.defineProperty({ ...complete, extra: true }, "DefaultMenu", { enumerable: false }));
  let nested = false;
  refused(new Proxy(complete, {
    ownKeys() {
      installPresentation(complete);
      nested = true;
      throw new Error("interrupted");
    },
  }));
  expect(nested).toBe(false);
  refused(Object.fromEntries(entries.slice(1)));
  // A package built against the 51-role table must be rebuilt.
  refused(Object.fromEntries(entries.filter(([key]) => key !== "DefaultSearchRow")));
  refused({ ...complete, extra: () => null });
  refused({ ...complete, DefaultRailItem: null });
  let reads = 0;
  refused({ ...complete, get DefaultMenu() { reads++; return original.DefaultMenu; } });
  expect(reads).toBe(0);
  const replacement = () => null;
  const source = { ...complete, DefaultMenu: replacement };
  installPresentation(source);
  expect(Object.isFrozen(presentation())).toBe(true);
  expect(Object.is(presentation().DefaultMenu, replacement)).toBe(true);
  Object.assign(source, { DefaultMenu: original.DefaultMenu });
  expect(Object.is(presentation().DefaultMenu, replacement)).toBe(true);
  refused(complete);
});
