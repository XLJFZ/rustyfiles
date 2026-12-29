import AppKit

/// File operations, run off the main thread by the caller. Names for new and copied items
/// follow the Windows app: "New folder", "New folder (2)", "report - Copy", "report - Copy (2)".
enum FileOps {
    struct Failure: LocalizedError {
        let message: String
        var errorDescription: String? { message }
    }

    /// `base` (+ extension) in `dir`, made unique with " (2)", " (3)" … before the extension.
    static func unique(_ base: String, ext: String, in dir: URL) -> URL {
        let fm = FileManager.default
        func url(_ stem: String) -> URL {
            dir.appendingPathComponent(ext.isEmpty ? stem : "\(stem).\(ext)")
        }
        var candidate = url(base)
        var n = 2
        while fm.fileExists(atPath: candidate.path) {
            candidate = url("\(base) (\(n))")
            n += 1
        }
        return candidate
    }

    static func newFolder(in dir: URL) throws -> URL {
        let url = unique(String(localized: "New folder"), ext: "", in: dir)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: false)
        return url
    }

    /// Whether `dir` is `src` or lies inside it. The folders up from `dir` (links resolved) are
    /// compared with `src` by file identity, so a link or other letter case on a disk that
    /// ignores case can't hide `src` (issue 759). Where the disk gives no identity, the resolved
    /// paths are compared, without case when the disk ignores it. A link as `src` is copied as
    /// a link, so it is compared by its own path only.
    static func isInside(_ dir: URL, _ src: URL) -> Bool {
        func within(_ d: String, _ s: String) -> Bool { d == s || d.hasPrefix(s + "/") }
        if within(dir.standardizedFileURL.path, src.standardizedFileURL.path) { return true }
        let keys: Set<URLResourceKey> = [.fileResourceIdentifierKey, .isSymbolicLinkKey, .volumeSupportsCaseSensitiveNamesKey]
        guard let values = try? src.resourceValues(forKeys: keys), values.isSymbolicLink != true else { return false }
        let to = dir.resolvingSymlinksInPath()
        guard let id = values.fileResourceIdentifier else {
            let s = src.resolvingSymlinksInPath().path, d = to.path
            return values.volumeSupportsCaseSensitiveNames == false ? within(d.lowercased(), s.lowercased()) : within(d, s)
        }
        var u = to
        while true {
            if let other = try? u.resourceValues(forKeys: [.fileResourceIdentifierKey]).fileResourceIdentifier,
               other.isEqual(id) { return true }
            if u.path == "/" { return false }
            u = u.deletingLastPathComponent()
        }
    }

    /// Copies (or moves) `urls` into `dir`. A copy into the folder it came from is named
    /// "name - Copy"; anything else whose name is taken gets " (2)" and so on. Nothing is
    /// overwritten. Returns the new items.
    static func paste(_ urls: [URL], into dir: URL, move: Bool) throws -> [URL] {
        let fm = FileManager.default
        var made: [URL] = []
        for src in urls {
            let ext = src.pathExtension
            let stem = src.deletingPathExtension().lastPathComponent
            var dest = dir.appendingPathComponent(src.lastPathComponent)
            if move && src.deletingLastPathComponent().standardizedFileURL == dir.standardizedFileURL { continue }
            if isInside(dir, src) {
                throw Failure(message: String(localized: "“\(src.lastPathComponent)” can’t be put inside itself."))
            }
            if fm.fileExists(atPath: dest.path) {
                let sameFolder = src.deletingLastPathComponent().standardizedFileURL == dir.standardizedFileURL
                dest = unique(sameFolder ? "\(stem) - " + String(localized: "Copy") : stem, ext: ext, in: dir)
            }
            if move {
                try fm.moveItem(at: src, to: dest)
            } else {
                try fm.copyItem(at: src, to: dest)
            }
            made.append(dest)
        }
        return made
    }

    /// Moves `urls` to the Trash; returns (where each went, where it was) for the undo.
    static func trash(_ urls: [URL]) throws -> [(from: URL, to: URL)] {
        var out: [(from: URL, to: URL)] = []
        for u in urls {
            var result: NSURL?
            try FileManager.default.trashItem(at: u, resultingItemURL: &result)
            if let r = result as URL? { out.append((from: r, to: u)) }
        }
        TrashBin.remember(out)
        return out
    }

    /// As `trash`, but the items on a volume that has no Trash (an SMB share, say) are handed
    /// back instead of failing the lot, so they can be offered for deleting for good, as Finder
    /// does (issue 1312). Any other error ends it; what was moved before it can still be undone.
    static func trashKeepingNoTrash(_ urls: [URL]) -> (moved: [(from: URL, to: URL)], noTrash: [URL], error: Error?) {
        var out: [(from: URL, to: URL)] = []
        var noTrash: [URL] = []
        var failed: Error?
        for u in urls {
            var result: NSURL?
            do {
                try FileManager.default.trashItem(at: u, resultingItemURL: &result)
            } catch let e as NSError where e.domain == NSCocoaErrorDomain && e.code == NSFeatureUnsupportedError {
                noTrash.append(u)
                continue
            } catch {
                failed = error
                break
            }
            if let r = result as URL? { out.append((from: r, to: u)) }
        }
        TrashBin.remember(out)
        return (out, noTrash, failed)
    }

    static func rename(_ url: URL, to name: String) throws -> URL {
        guard !name.contains("/"), name != ".", name != ".." else {
            throw Failure(message: String(localized: "A name can’t contain “/”."))
        }
        let dest = url.deletingLastPathComponent().appendingPathComponent(name)
        // a change of case only is a rename of its own on a case-insensitive disk
        if dest.path.lowercased() != url.path.lowercased(), FileManager.default.fileExists(atPath: dest.path) {
            throw Failure(message: String(localized: "There is already an item named “\(name)”."))
        }
        try FileManager.default.moveItem(at: url, to: dest)
        return dest
    }

    /// Tells open windows that these folders' contents changed, so inactive panes,
    /// other windows and volumes without kqueue events refresh at once.
    @MainActor
    static func notifyChanged(_ folders: [URL]) {
        var paths: Set<String> = []
        for u in folders where u.isFileURL {
            paths.insert(u.standardizedFileURL.path)
            paths.insert(u.resolvingSymlinksInPath().standardizedFileURL.path)
        }
        guard !paths.isEmpty else { return }
        NotificationCenter.default.post(name: .rfFoldersChanged, object: paths)
    }
}

/// The clipboard for files. macOS has no "cut" for files, so a cut is remembered here along
/// with the pasteboard's change count: a paste moves only while that copy is still on it.
extension Notification.Name {
    static let rfCutChanged = Notification.Name("rustyfiles.cutChanged")
    /// A folder's size was worked out; the object is its path.
    static let rfFolderSized = Notification.Name("rustyfiles.folderSized")
    /// Folders whose contents changed through an in-app operation; the object is `Set<String>` of folder paths.
    static let rfFoldersChanged = Notification.Name("rustyfiles.foldersChanged")
}

@MainActor
enum Clipboard {
    private static var cutChangeCount: Int?
    /// The paths cut and not yet pasted: they are drawn faded until then, or until something
    /// else goes on the clipboard (as on Windows).
    private(set) static var cutPaths: Set<String> = []
    private static var watch: Timer?

    static func isCut(_ path: String) -> Bool { !cutPaths.isEmpty && cutPaths.contains(path) }

    static func put(_ urls: [URL], cut: Bool) {
        guard !urls.isEmpty else { return }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.writeObjects(urls as [NSURL])
        cutChangeCount = cut ? pb.changeCount : nil
        setCut(cut ? Set(urls.map(\.path)) : [])
        guard cut else { return }
        // the pasteboard says nothing when another app writes to it; look once a second (one
        // timer: a second Cut must not leave the first one running)
        watch?.invalidate()
        watch = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { _ in
            MainActor.assumeIsolated {
                if cutChangeCount != NSPasteboard.general.changeCount {
                    cutChangeCount = nil
                    setCut([])
                }
            }
        }
    }

    private static func setCut(_ paths: Set<String>) {
        if paths.isEmpty { watch?.invalidate(); watch = nil }
        guard paths != cutPaths else { return }
        cutPaths = paths
        NotificationCenter.default.post(name: .rfCutChanged, object: nil)
    }

    static var hasFiles: Bool {
        NSPasteboard.general.canReadObject(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true])
    }

    /// The files to paste and whether they move. A cut is used up by its paste.
    static func take() -> ([URL], Bool)? {
        let pb = NSPasteboard.general
        guard let urls = pb.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL], !urls.isEmpty else {
            return nil
        }
        let move = cutChangeCount == pb.changeCount
        if move {
            cutChangeCount = nil
            pb.clearContents()
            setCut([])
        }
        return (urls, move)
    }
}

/// Watches one folder and calls `onChange` (debounced) when something in it is added,
/// removed or renamed.
final class DirectoryWatcher {
    private var source: DispatchSourceFileSystemObject?
    private var pending: DispatchWorkItem?

    init?(url: URL, onChange: @escaping @MainActor () -> Void) {
        let fd = open(url.path, O_EVTONLY)
        guard fd >= 0 else { return nil }
        let s = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: [.write, .delete, .rename, .link], queue: .main)
        s.setEventHandler { [weak self] in
            self?.pending?.cancel()
            let work = DispatchWorkItem { MainActor.assumeIsolated { onChange() } }
            self?.pending = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
        }
        s.setCancelHandler { close(fd) }
        s.resume()
        source = s
    }

    deinit {
        pending?.cancel()
        source?.cancel()
    }
}
