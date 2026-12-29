import AppKit

/// The Trash (the Windows app's Recycle Bin view): where each item came from, putting it
/// back, deleting for good, emptying.
///
/// macOS keeps the original places in a private Finder file, so rustyfiles remembers the ones
/// it moved there itself; those can be put back. Finder's own are left to Finder.
@MainActor
enum TrashBin {
    static let url = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash")
    private static let key = "trashOrigins"

    static func contains(_ u: URL?) -> Bool {
        guard let u else { return false }
        let p = u.standardizedFileURL.path, t = url.standardizedFileURL.path
        return p == t || p.hasPrefix(t + "/")
    }

    static func isTrash(_ u: URL?) -> Bool { u?.standardizedFileURL.path == url.standardizedFileURL.path }

    /// Remembers that `trashed` (in the Trash) came from `origin`.
    nonisolated static func remember(_ pairs: [(from: URL, to: URL)]) {
        var map = UserDefaults.standard.dictionary(forKey: key) as? [String: String] ?? [:]
        for p in pairs { map[p.from.standardizedFileURL.path] = p.to.path }
        // forget what is no longer there
        map = map.filter { FileManager.default.fileExists(atPath: $0.key) }
        UserDefaults.standard.set(map, forKey: key)
    }

    static func origin(of trashed: URL) -> URL? {
        let map = UserDefaults.standard.dictionary(forKey: key) as? [String: String] ?? [:]
        return map[trashed.standardizedFileURL.path].map { URL(fileURLWithPath: $0) }
    }

    /// Puts the items back where they were (a name taken there gets " (2)"); returns
    /// (where it went, where it was in the Trash) for the undo.
    nonisolated static func putBack(_ pairs: [(trashed: URL, origin: URL)]) throws -> [(from: URL, to: URL)] {
        let fm = FileManager.default
        var done: [(from: URL, to: URL)] = []
        for p in pairs {
            var dest = p.origin
            try fm.createDirectory(at: dest.deletingLastPathComponent(), withIntermediateDirectories: true)
            if fm.fileExists(atPath: dest.path) {
                dest = FileOps.unique(dest.deletingPathExtension().lastPathComponent, ext: dest.pathExtension, in: dest.deletingLastPathComponent())
            }
            try fm.moveItem(at: p.trashed, to: dest)
            done.append((from: dest, to: p.trashed))
        }
        return done
    }

    /// Asks, then deletes for good (this can't be undone).
    static func confirmDelete(_ urls: [URL], everything: Bool, in window: NSWindow?) -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = everything
            ? String(localized: "Empty the Trash?")
            : urls.count == 1 ? String(localized: "Delete “\(urls[0].lastPathComponent)” immediately?")
            : String(localized: "Delete these \(urls.count) items immediately?")
        alert.informativeText = String(localized: "This can’t be undone.")
        alert.addButton(withTitle: everything ? String(localized: "Empty Trash") : String(localized: "Delete"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.buttons[0].hasDestructiveAction = true
        return alert.runModal() == .alertFirstButtonReturn
    }

    /// One item at a time across every delete: two that remove the same folder pull its contents
    /// from under each other, and both fail. Held for an item, not for the whole run: a run that
    /// waited for another's end could then delete a newer item that got an old one's name.
    private nonisolated static let deleting = NSLock()

    /// An item that is already gone (Finder or another delete took it) is what was asked for: it
    /// is passed over, not an error that leaves the rest behind.
    nonisolated static func delete(_ urls: [URL]) throws {
        let fm = FileManager.default
        for u in urls {
            try deleting.withLock {
                // a locked item first loses its lock
                var v = URLResourceValues()
                v.isUserImmutable = false
                var w = u
                try? w.setResourceValues(v)
                do {
                    try fm.removeItem(at: u)
                } catch let e as CocoaError where e.code == .fileNoSuchFile && (try? fm.attributesOfItem(atPath: u.path)) == nil {
                    // (attributesOfItem looks at a link itself: a link to nothing is still there)
                }
            }
        }
    }

    /// Empty Trash from anywhere (the menu bar, the sidebar, the Trash itself), asked first. `failed` says why when an item can't go.
    /// (`folder` and `answer`: the self-test's own Trash and its answer.)
    static func empty(_ folder: URL = url, window: NSWindow?, answer: Bool? = nil, failed: ((String) -> Void)? = nil,
                      then done: @escaping @MainActor () -> Void = {}) {
        Task.detached(priority: .userInitiated) {
            let all = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil, options: [])
            // (asked from the run loop, never from inside a block of the main queue: see ConflictDialog)
            RunLoop.main.perform(inModes: [.common]) {
                MainActor.assumeIsolated {
                    // (without Full Disk Access it can't be told whether there is anything in it)
                    guard let all else { return offerAccess() }
                    guard !all.isEmpty else { return NSSound.beep() }
                    guard answer ?? confirmDelete(all, everything: true, in: window) else { return }
                    remove(all, from: folder, failed: failed, then: done)
                }
            }
        }
    }

    private static func remove(_ all: [URL], from folder: URL, failed: ((String) -> Void)?, then done: @escaping @MainActor () -> Void) {
        Task.detached(priority: .userInitiated) {
            let result = Result { try delete(all) }
            await MainActor.run {
                if case .failure(let e) = result {
                    let title = String(localized: "Emptying the Trash"), why = e.localizedDescription
                    Log.write(title + ": " + why)
                    if let failed { failed(why) } else { StatusCenter.shared.failed(title: title, message: why) }
                }
                // (also after an error: some of it may be gone)
                FileOps.notifyChanged([folder])
                done()
            }
        }
    }

    private static func offerAccess() {
        let a = NSAlert()
        let name = String(localized: "Trash")
        a.messageText = String(localized: "rustyfiles can’t open “\(name)” because it doesn’t have permission. You can give it access in System Settings › Privacy & Security › Full Disk Access.")
        a.addButton(withTitle: String(localized: "Open Privacy Settings"))
        a.addButton(withTitle: String(localized: "Cancel"))
        NSApp.activate()
        if a.runModal() == .alertFirstButtonReturn { openPrivacySettings() }
    }

    static func openPrivacySettings() {
        NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")!)
    }
}
