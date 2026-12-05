import AppKit
import CoreGraphics
import Foundation

// Restrict every operation to a logged-in native session and the exact installed bundle.
let args = CommandLine.arguments
guard args.count >= 3 else { exit(2) }
let mode = args[1]
guard ((mode == "ready" || mode == "window") && args.count == 3) ||
      (mode == "quit" && args.count == 5) else { exit(2) }
let url = URL(fileURLWithPath: args[2], isDirectory: true).standardizedFileURL.resolvingSymlinksInPath()
let identifier = "com.ejupilabs.kareero"
guard let session = CGSessionCopyCurrentDictionary() as? [String: Any],
      let console = session[kCGSessionOnConsoleKey], let login = session[kCGSessionLoginDoneKey],
      let uid = session[kCGSessionUserIDKey],
      CFGetTypeID(console as CFTypeRef) == CFBooleanGetTypeID(),
      CFGetTypeID(login as CFTypeRef) == CFBooleanGetTypeID(),
      CFGetTypeID(uid as CFTypeRef) == CFNumberGetTypeID(),
      (console as? Bool) == true, (login as? Bool) == true,
      (uid as? NSNumber)?.doubleValue == Double(geteuid()),
      let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements],
                                              kCGNullWindowID) as? [[String: Any]] else { exit(3) }
let apps = NSRunningApplication.runningApplications(withBundleIdentifier: identifier)
if mode == "ready" { exit(apps.isEmpty ? 0 : 4) }
guard apps.count == 1, let app = apps.first,
      app.bundleURL?.standardizedFileURL.resolvingSymlinksInPath().path == url.path,
      app.executableURL?.standardizedFileURL.resolvingSymlinksInPath().path ==
        url.appendingPathComponent("Contents/MacOS/kareero").path,
      app.processIdentifier > 0, !app.isTerminated,
      let launchTime = app.launchDate?.timeIntervalSinceReferenceDate,
      launchTime.isFinite, launchTime > 0 else { exit(5) }
guard windows.contains(where: { row in
    guard (row[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value == app.processIdentifier,
          (row[kCGWindowLayer as String] as? NSNumber)?.intValue == 0,
          let box = row[kCGWindowBounds as String] as? [String: Any],
          let w = box["Width"] as? NSNumber, let h = box["Height"] as? NSNumber else { return false }
    return w.intValue > 100 && h.intValue > 100
}) else { exit(6) }
if mode == "window" {
    print(app.processIdentifier, launchTime.bitPattern)
    exit(0)
}
guard Int32(args[3]) == app.processIdentifier,
      UInt64(args[4]) == launchTime.bitPattern, !app.isTerminated else { exit(5) }
exit(app.terminate() ? 0 : 7)
