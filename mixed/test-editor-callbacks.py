#!/usr/bin/env python3
"""Focused positive and negative-control tests for TextSheet and VpnLinkSheet callbacks.

Compiles mixed/TextEditor.tsx and mixed/Vpn.tsx with the pinned nsh CLI and
exercises retained callbacks before cleanup to prove stale drafts cannot be
re-stamped onto a different editor mount, surface, or subject, while same-editor
updates preserve typing and submission.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

REPO_ROOT = Path(__file__).resolve().parents[1]
MIXED_DIR = REPO_ROOT / "mixed"


def find_nsh_cli() -> Path:
    return Path(os.environ.get("NSH_CLI", REPO_ROOT.parent / "nsh-patina/target/release/nsh"))


HARNESS_JS = r"""
const fs = require("node:fs");
let code = fs.readFileSync(process.argv[2], "utf8");
code = code
  .replace(/^import .*$/gm, "")
  .replace(/^export \{.*$/gm, "return { editorFor, VpnLinkSheet };");

const handlers = new Map();
const nodes = new Map();
let nextNodeId = 1;
let inserts = [];
let effects = [];
let cleanups = [];
const rt = {
  target() {},
  setup() {},
  element(tag) { return { id: nextNodeId++, tag, props: {}, bound: {} }; },
  prop(node, k, v) {
    node.props[k] = v;
    if (k === "testID" && typeof v === "string") {
      nodes.set(v, node);
    }
    if (k.startsWith("on") && typeof v === "function") {
      handlers.set((node.props.testID || node.tag) + ":" + k, v);
    }
  },
  bindProp(node, k, fn) {
    node.bound[k] = fn;
    rt.prop(node, k, fn());
  },
  append(_p, c) { if (typeof c === "function") c(); },
  insert(_p, c) {
    if (typeof c === "function") {
      inserts.push(c);
      c();
    }
  },
  component(fn, props) { return fn(props || {}); },
};
function refreshBound() {
  for (const node of nodes.values()) {
    for (const [k, fn] of Object.entries(node.bound)) {
      rt.prop(node, k, fn());
    }
  }
}
function rerunInserts() {
  for (const fn of [...inserts]) fn();
  refreshBound();
}
function signal(init) {
  let v = init;
  const fn = () => v;
  fn.set = (n) => { v = n; };
  return fn;
}
function computed(fn) { return fn; }
function effect(fn) { effects.push(fn); fn(); }
function cleanup(fn) { cleanups.push(fn); }

const { editorFor, VpnLinkSheet } = new Function(
  "rt", "append", "bindProp", "component", "element", "insert", "prop", "setup",
  "cleanup", "computed", "effect", "signal",
  code
)(rt, rt.append, rt.bindProp, rt.component, rt.element, rt.insert, rt.prop, rt.setup,
  cleanup, computed, effect, signal);

function makeFrame(over) {
  return {
    panelBg: "#111820", altBg: "#1B2631", accentLight: "#4EA1FF", accentMain: "#4EA1FF",
    textFactor: 1, surface: 0, version: 1, close: 0, commit: 10, commitRequest: 0,
    dismiss: 11, minus: 0, mount: 1, plus: 0, pages: [], rows: [], options: [],
    form: "text", subject: "Device name", initial: "OldName", message: "",
    amount: "", range: "", cancel: "Cancel", save: "Save", help: "", ...over,
  };
}

// 1. TextSheet: same-editor version update preserves draft and submits updated version.
const textSame = [];
const textFrame = signal(makeFrame({ form: "text", surface: 0, mount: 1, version: 1, subject: "Device name", initial: "Initial", commit: 10, dismiss: 11, commitRequest: 0 }));
const textApi = {
  frame: async () => textFrame,
  send(c) { textSame.push({ kind: "send", ...c }); },
  submit(c) { textSame.push({ kind: "submit", ...c }); },
};
editorFor(textFrame, textApi, () => null, () => null)();
handlers.get("edit:onChange")({ value: "TypedDraft" });
textFrame.set(makeFrame({ form: "text", surface: 0, mount: 1, version: 2, subject: "Device name", initial: "Initial", message: "Validation error", commit: 12, dismiss: 13, commitRequest: 0 }));
handlers.get("save:onPress")();
// Same-editor hardware OK commitRequest bump submits the preserved draft.
textFrame.set(makeFrame({ form: "text", surface: 0, mount: 1, version: 3, subject: "Device name", initial: "Initial", commit: 14, dismiss: 15, commitRequest: 1 }));
effects.forEach((e) => e());

// 2. TextSheet negative controls: retained callbacks before cleanup across mount/subject/surface/form change.
const textStale = [];
const staleTextApi = {
  frame: async () => textFrame,
  send(c) { textStale.push({ kind: "send", ...c }); },
  submit(c) { textStale.push({ kind: "submit", ...c }); },
};
handlers.clear(); effects = []; cleanups = [];
textFrame.set(makeFrame({ form: "text", surface: 0, mount: 1, version: 1, subject: "Device name", initial: "Old", commit: 10, dismiss: 11, commitRequest: 0 }));
editorFor(textFrame, staleTextApi, () => null, () => null)();
handlers.get("edit:onChange")({ value: "StaleText" });
const saveBtn = handlers.get("save:onPress");
const cancelBtn = handlers.get("cancel:onPress");
const editSubmit = handlers.get("edit:onSubmit");
const editChange = handlers.get("edit:onChange");

for (const next of [
  { mount: 2, version: 1, subject: "Device name", commit: 20, dismiss: 21, commitRequest: 1 },
  { mount: 1, version: 2, subject: "Proxy URL", commit: 22, dismiss: 23, commitRequest: 2 },
  { surface: 1, mount: 1, version: 2, subject: "Device name", commit: 24, dismiss: 25, commitRequest: 3 },
  { form: "pages", mount: 1, version: 2, subject: "", commit: 26, dismiss: 27, commitRequest: 4 },
]) {
  textFrame.set(makeFrame(next));
  editChange({ value: "MutatedWhileStale" });
  saveBtn();
  cancelBtn();
  editSubmit();
  effects.forEach((e) => e());
}

// 3. VpnLinkSheet: busy read-only + stable Cancel/Submit identity + retry; stale callbacks send nothing.
handlers.clear(); nodes.clear(); inserts = []; effects = []; cleanups = [];
const vpnSame = [];
const vpnFrame = signal(makeFrame({ form: "vpn-link", surface: 0, mount: 3, version: 1, subject: "VPN Link", initial: "wg://init", commit: 30, dismiss: 31 }));
const vpnApi = {
  frame: async () => vpnFrame,
  send(c) { vpnSame.push({ kind: "send", ...c }); },
  submit(c) { vpnSame.push({ kind: "submit", ...c }); },
};
VpnLinkSheet({ read: vpnFrame, api: vpnApi });
const idleIds = {
  input: nodes.get("vpn-link-input").id,
  cancel: nodes.get("vpn-link-cancel").id,
  submit: nodes.get("vpn-link-submit").id,
};
const idleState = {
  readonly: Boolean(nodes.get("vpn-link-input").props.readonly),
  submitDisabled: Boolean(nodes.get("vpn-link-submit").props.disabled),
};
handlers.get("vpn-link-input:onChange")({ value: "wg://typed" });

// Transition idle -> busy (commit === 0, dismiss === 31).
vpnFrame.set(makeFrame({ form: "vpn-link", surface: 0, mount: 3, version: 2, subject: "VPN Link", initial: "wg://init", message: "Checking link…", commit: 0, dismiss: 31 }));
rerunInserts();
const busyIds = {
  input: nodes.get("vpn-link-input").id,
  cancel: nodes.get("vpn-link-cancel").id,
  submit: nodes.get("vpn-link-submit").id,
};
const busyState = {
  readonly: Boolean(nodes.get("vpn-link-input").props.readonly),
  submitDisabled: Boolean(nodes.get("vpn-link-submit").props.disabled),
};
// Editing and submitting while busy must be ignored; draft stays intact; Cancel stays active.
handlers.get("vpn-link-input:onChange")({ value: "wg://edited-while-busy" });
handlers.get("vpn-link-submit:onPress")();
handlers.get("vpn-link-input:onSubmit")();
refreshBound();
const draftAfterBusyEdit = nodes.get("vpn-link-input").props.value;
handlers.get("vpn-link-cancel:onPress")();

// Transition busy -> error (commit === 32, version 3): input editable again, draft preserved, retry succeeds.
vpnFrame.set(makeFrame({ form: "vpn-link", surface: 0, mount: 3, version: 3, subject: "VPN Link", initial: "wg://init", message: "Bad link", commit: 32, dismiss: 33 }));
rerunInserts();
const errorIds = {
  input: nodes.get("vpn-link-input").id,
  cancel: nodes.get("vpn-link-cancel").id,
  submit: nodes.get("vpn-link-submit").id,
};
const errorState = {
  readonly: Boolean(nodes.get("vpn-link-input").props.readonly),
  submitDisabled: Boolean(nodes.get("vpn-link-submit").props.disabled),
};
handlers.get("vpn-link-submit:onPress")();
handlers.get("vpn-link-input:onChange")({ value: "wg://retried" });
handlers.get("vpn-link-input:onSubmit")();

const vpnBusyCheck = {
  idleIds, busyIds, errorIds,
  idleState, busyState, errorState,
  draftAfterBusyEdit,
};

const vpnStale = [];
const staleVpnApi = {
  frame: async () => vpnFrame,
  send(c) { vpnStale.push({ kind: "send", ...c }); },
  submit(c) { vpnStale.push({ kind: "submit", ...c }); },
};
handlers.clear(); nodes.clear(); inserts = []; effects = []; cleanups = [];
vpnFrame.set(makeFrame({ form: "vpn-link", surface: 0, mount: 3, version: 1, subject: "VPN Link", initial: "wg://old", commit: 30, dismiss: 31 }));
VpnLinkSheet({ read: vpnFrame, api: staleVpnApi });
handlers.get("vpn-link-input:onChange")({ value: "wg://stale" });
const vpnSubmitBtn = handlers.get("vpn-link-submit:onPress");
const vpnCancelBtn = handlers.get("vpn-link-cancel:onPress");
const vpnEnter = handlers.get("vpn-link-input:onSubmit");
const vpnChange = handlers.get("vpn-link-input:onChange");

for (const next of [
  { form: "vpn-link", mount: 4, version: 1, subject: "VPN Link", commit: 40, dismiss: 41 },
  { form: "vpn-link", mount: 3, version: 2, subject: "Other VPN", commit: 42, dismiss: 43 },
  { form: "vpn-link", surface: 1, mount: 3, version: 2, subject: "VPN Link", commit: 44, dismiss: 45 },
  { form: "pages", mount: 3, version: 2, subject: "", commit: 46, dismiss: 47 },
]) {
  vpnFrame.set(makeFrame(next));
  vpnChange({ value: "wg://mutated" });
  vpnSubmitBtn();
  vpnCancelBtn();
  vpnEnter();
}
// After cleanup, callbacks must also be inert even if the original frame is still active.
vpnFrame.set(makeFrame({ form: "vpn-link", surface: 0, mount: 3, version: 5, subject: "VPN Link", commit: 48, dismiss: 49 }));
cleanups.forEach((fn) => fn());
vpnChange({ value: "wg://after-cleanup" });
vpnSubmitBtn();
vpnEnter();

console.log(JSON.stringify({ textSame, textStale, vpnSame, vpnBusyCheck, vpnStale }));
"""


class EditorCallbackTests(unittest.TestCase):
    def _build_and_run(self, tmp: Path) -> dict:
        nsh = find_nsh_cli()
        self.assertTrue(nsh.is_file(), f"pinned nsh CLI not found at {nsh}")
        entry = tmp / "Entry.tsx"
        entry.write_text(
            f'import {{ editorFor }} from "{MIXED_DIR / "TextEditor"}";\n'
            f'import {{ VpnLinkSheet }} from "{MIXED_DIR / "Vpn"}";\n'
            "export { editorFor, VpnLinkSheet };\n",
            encoding="utf-8",
        )
        out = tmp / "out"
        subprocess.run([str(nsh), "build", str(entry), "-o", str(out)], check=True, capture_output=True)
        harness = tmp / "harness.js"
        harness.write_text(HARNESS_JS, encoding="utf-8")
        proc = subprocess.run(
            ["node", str(harness), str(out / "bundle.js")],
            check=True,
            capture_output=True,
            text=True,
        )
        return json.loads(proc.stdout)

    def test_same_editor_updates_preserved_and_stale_callbacks_blocked(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            res = self._build_and_run(Path(td))
        # Positive: same-editor version + commitRequest updates preserve draft and submit.
        self.assertEqual(
            res["textSame"],
            [
                {"kind": "send", "surface": 0, "mount": 1, "version": 2, "action": 12, "input": "TypedDraft"},
                {"kind": "submit", "surface": 0, "mount": 1, "version": 3, "action": 14, "input": "TypedDraft"},
            ],
        )
        self.assertEqual(
            res["vpnSame"],
            [
                {"kind": "send", "surface": 0, "mount": 3, "version": 2, "action": 31, "input": ""},
                {"kind": "send", "surface": 0, "mount": 3, "version": 3, "action": 32, "input": "wg://typed"},
                {"kind": "submit", "surface": 0, "mount": 3, "version": 3, "action": 32, "input": "wg://retried"},
            ],
        )
        # O1/O2: input is readonly while busy, draft is untouched, Cancel/Submit/Input keep stable node IDs, and retry works.
        busy = res["vpnBusyCheck"]
        self.assertEqual(busy["idleState"], {"readonly": False, "submitDisabled": False})
        self.assertEqual(busy["busyState"], {"readonly": True, "submitDisabled": True})
        self.assertEqual(busy["errorState"], {"readonly": False, "submitDisabled": False})
        self.assertEqual(busy["draftAfterBusyEdit"], "wg://typed")
        self.assertEqual(busy["idleIds"], busy["busyIds"])
        self.assertEqual(busy["idleIds"], busy["errorIds"])
        # Negative controls: stale retained callbacks before/after cleanup send zero commands.
        self.assertEqual(res["textStale"], [])
        self.assertEqual(res["vpnStale"], [])


if __name__ == "__main__":
    unittest.main()
