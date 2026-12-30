// Temporary: presses a named button in NeatCraft through the macOS accessibility interface.
import AppKit
import ApplicationServices
let pid = pid_t(CommandLine.arguments[1])!, name = CommandLine.arguments[2]
print("trusted:", AXIsProcessTrusted())
let app = AXUIElementCreateApplication(pid)
func get(_ e: AXUIElement, _ k: String) -> AnyObject? { var v: AnyObject?; return AXUIElementCopyAttributeValue(e, k as CFString, &v) == .success ? v : nil }
var seen: [String] = []
func find(_ e: AXUIElement, _ d: Int) -> AXUIElement? {
    let t = [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute].compactMap { get(e, $0) as? String }.filter { !$0.isEmpty }
    let role = get(e, kAXRoleAttribute) as? String ?? "?"
    if !t.isEmpty { seen.append("\(role):\(t[0])") }
    if role == "AXButton" && t.contains(name) { return e }
    if d > 30 { return nil }
    for c in (get(e, kAXChildrenAttribute) as? [AXUIElement]) ?? [] { if let f = find(c, d + 1) { return f } }
    return nil
}
for _ in 0..<40 {
    seen = []
    if let b = find(app, 0) { let r = AXUIElementPerformAction(b, kAXPressAction as CFString); print("pressed \(name):", r.rawValue); exit(r == .success ? 0 : 2) }
    usleep(500_000)
}
print("not found:", name, "saw:", seen.prefix(60)); exit(1)
