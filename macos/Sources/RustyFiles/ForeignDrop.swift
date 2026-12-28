import AppKit
import UniformTypeIdentifiers

/// What another app drops without a file of its own (Windows 0.9.3: pictures from a browser,
/// Outlook's attachments): file promises (Mail, Photos, Safari's pictures) are written into the
/// folder; a bare picture (Chrome) is saved as a PNG; a web link becomes a .webloc.
@MainActor
enum ForeignDrop {
    static let types: [NSPasteboard.PasteboardType] = [.png, .tiff, .URL]

    static func carries(_ info: NSDraggingInfo) -> Bool {
        let pb = info.draggingPasteboard
        if ArchiveDrag.current == nil, pb.canReadObject(forClasses: [NSFilePromiseReceiver.self], options: nil) { return true }
        if pb.data(forType: .png) != nil || pb.data(forType: .tiff) != nil { return true }
        return webLink(pb) != nil
    }

    private static func webLink(_ pb: NSPasteboard) -> URL? {
        guard let u = (pb.readObjects(forClasses: [NSURL.self], options: nil) as? [URL])?.first, !u.isFileURL,
              let scheme = u.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return nil }
        return u
    }

    /// Collects file-promise callbacks on the main queue without `DispatchGroup` (issue 6979).
    /// A single `NSFilePromiseReceiver` can invoke its `reader` block multiple times (legacy
    /// `NSFilesPromisePboardType` drags such as Cyberduck < 9.8 bundle multiple files on one
    /// pasteboard item) or zero times (if the source cancels with no names), so pairing one
    /// `group.enter()` per receiver with `group.leave()` in `reader` traps libdispatch.
    final class PromiseCollector: @unchecked Sendable {
        private var remaining = 0
        private var made: [URL] = []
        private var firstError: Error?
        private let done: ([URL], Error?) -> Void

        init(done: @escaping ([URL], Error?) -> Void) {
            self.done = done
        }

        /// Called synchronously on the main thread right after `receivePromisedFiles(...)`
        /// returns, when `r.fileNames` has been populated for that receiver.
        func expect(_ count: Int) {
            precondition(Thread.isMainThread)
            remaining += max(0, count)
        }

        func record(url: URL, error: Error?) {
            DispatchQueue.main.async {
                if self.remaining > 0 {
                    if let error { self.firstError = self.firstError ?? error } else { self.made.append(url) }
                    self.remaining -= 1
                    if self.remaining == 0 {
                        let urls = self.made
                        let err = self.firstError
                        self.made = []
                        self.firstError = nil
                        self.done(urls, err)
                    }
                } else if let error {
                    self.done([], error)
                } else {
                    self.done([url], nil)
                }
            }
        }
    }

    /// Writes what was dropped into `dest`; `done` gets the new items (on the main thread).
    static func receive(_ info: NSDraggingInfo, into dest: URL, done: @escaping ([URL], Error?) -> Void) {
        let pb = info.draggingPasteboard
        if let receivers = pb.readObjects(forClasses: [NSFilePromiseReceiver.self], options: nil) as? [NSFilePromiseReceiver], !receivers.isEmpty {
            let queue = OperationQueue()
            queue.qualityOfService = .userInitiated
            let collector = PromiseCollector(done: done)
            for r in receivers {
                r.receivePromisedFiles(atDestination: dest, options: [:], operationQueue: queue) { url, error in
                    collector.record(url: url, error: error)
                }
                collector.expect(r.fileNames.count)
            }
            return
        }
        let name = suggestedName(pb)
        if let data = pb.data(forType: .png) ?? pb.data(forType: .tiff).flatMap({ NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:]) }) {
            let to = FileOps.unique(name ?? String(localized: "Picture"), ext: "png", in: dest)
            do {
                try data.write(to: to, options: .withoutOverwriting)
                done([to], nil)
            } catch { done([], error) }
            return
        }
        if let link = webLink(pb) {
            let title = (pb.string(forType: NSPasteboard.PasteboardType("public.url-name")) ?? link.host ?? "Link")
                .replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-")
            let to = FileOps.unique(title, ext: "webloc", in: dest)
            do {
                let plist = try PropertyListSerialization.data(fromPropertyList: ["URL": link.absoluteString], format: .xml, options: 0)
                try plist.write(to: to, options: .withoutOverwriting)
                done([to], nil)
            } catch { done([], error) }
        }
    }

    /// A picture's name from the link it came from (its last part, without the extension).
    private static func suggestedName(_ pb: NSPasteboard) -> String? {
        guard let u = (pb.readObjects(forClasses: [NSURL.self], options: nil) as? [URL])?.first, !u.isFileURL else { return nil }
        let base = (u.lastPathComponent as NSString).deletingPathExtension
        return base.isEmpty || base == "/" ? nil : base
    }
}
