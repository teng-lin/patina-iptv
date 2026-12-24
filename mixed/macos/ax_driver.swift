// Accessibility client for rollback_check.py. It acts only on the process ID it
// is given and never posts mouse or keyboard events to the desktop.
import AppKit
import ApplicationServices

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}

func string(_ element: AXUIElement, _ name: String) -> String {
    attribute(element, name) as? String ?? ""
}

func labels(_ element: AXUIElement) -> [String] {
    [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute, kAXPlaceholderValueAttribute]
        .map { string(element, $0) }.filter { !$0.isEmpty }
}

func walk(_ element: AXUIElement, _ depth: Int = 0, _ visit: (AXUIElement, Int) -> Bool) -> Bool {
    if depth > 80 { return false }
    if visit(element, depth) { return true }
    for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? []
    where walk(child, depth + 1, visit) { return true }
    return false
}

let arguments = Array(CommandLine.arguments.dropFirst())
if arguments == ["trusted"] { exit(AXIsProcessTrusted() ? 0 : 1) }
if arguments.count == 2, arguments[0] == "handler", let url = URL(string: arguments[1]) {
    print(NSWorkspace.shared.urlForApplication(toOpen: url)?.path ?? "none")
    exit(0)
}
guard arguments.count >= 2, let pid = pid_t(arguments[0]) else {
    fail("usage: ax_driver PID dump|quit|wait|press|set|gone [ROLE LABEL [TEXT]]")
}
let command = arguments[1]
let app = AXUIElementCreateApplication(pid)
AXUIElementSetMessagingTimeout(app, 5)

func windows() -> [AXUIElement] { attribute(app, kAXWindowsAttribute) as? [AXUIElement] ?? [] }

if command == "quit" {
    guard let running = NSRunningApplication(processIdentifier: pid), running.terminate() else {
        fail("the app did not accept a quit request")
    }
    exit(0)
}
if command == "dump" {
    for window in windows() {
        _ = walk(window) { element, depth in
            let names = labels(element)
            if !names.isEmpty {
                print(String(repeating: " ", count: depth) + string(element, kAXRoleAttribute), names)
            }
            return false
        }
    }
    exit(0)
}
guard arguments.count >= 4 else { fail("expected ROLE LABEL") }
let role = arguments[2]
// A trailing * matches a prefix. Roles use * for any.
let prefix = arguments[3].hasSuffix("*")
let wanted = prefix ? String(arguments[3].dropLast()) : arguments[3]

func pressable(_ element: AXUIElement) -> Bool {
    var names: CFArray?
    return AXUIElementCopyActionNames(element, &names) == .success
        && (names as? [String] ?? []).contains(kAXPressAction)
}

func find() -> AXUIElement? {
    var found: AXUIElement?
    for window in windows() where walk(window, 0, { element, _ in
        guard role == "*" || string(element, kAXRoleAttribute) == role,
              labels(element).contains(where: { prefix ? $0.hasPrefix(wanted) : $0 == wanted }),
              (attribute(element, kAXEnabledAttribute) as? Bool) ?? true,
              command != "press" || pressable(element) else { return false }
        found = element
        return true
    }) { break }
    return found
}

// Real time bounds the wait. The predicate is the observed state of the target.
let deadline = Date().addingTimeInterval(15)
while true {
    if kill(pid, 0) != 0 { fail("the app exited while waiting for \(role) \(wanted)") }
    let target = find()
    if command == "gone" { if target == nil { exit(0) } } else if let target {
        switch command {
        case "wait":
            print(labels(target).joined(separator: " | "))
        case "press":
            // Dispatched once: a refused press fails instead of being repeated.
            let result = AXUIElementPerformAction(target, kAXPressAction as CFString)
            if result != .success { fail("press refused for \(wanted): \(result.rawValue)") }
        case "set":
            guard arguments.count == 5 else { fail("expected TEXT") }
            AXUIElementSetAttributeValue(target, kAXFocusedAttribute as CFString, kCFBooleanTrue)
            let result = AXUIElementSetAttributeValue(target, kAXValueAttribute as CFString, arguments[4] as CFString)
            if result != .success { fail("value refused for \(wanted): \(result.rawValue)") }
        default: fail("unknown command \(command)")
        }
        exit(0)
    }
    if Date() > deadline { fail("timeout: \(command) \(role) \(wanted)") }
    usleep(100_000)
}
