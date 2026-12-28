import AppKit
import Darwin

// MARK: - undo

/// What undoing (or redoing) an operation does: every file operation is undone by moving
/// things back or by sending what it made to the Trash, so each step has an exact inverse.
/// Nothing is ever deleted for good: replaced items went to the Trash too.
enum FileOp: Sendable {
    case moves([(from: URL, to: URL)])
    case trash([URL])
    indirect case group([FileOp])

    /// An item left as it was, where it was to go (nil: the Trash, or a place that another item could go back to), and why.
    typealias Missed = (url: URL, to: URL?, why: String)

    /// Does what it can (nothing is overwritten), and returns what undoes that and the items it had to leave.
    func perform() -> (inverse: FileOp, missed: [Missed]) {
        var missed: [Missed] = []
        let inverse = perform(&missed)
        return (inverse, missed)
    }

    private func perform(_ missed: inout [Missed]) -> FileOp {
        let fm = FileManager.default
        // (not fileExists, which looks where a link points: a link to nothing is moved back too)
        func number(_ url: URL) -> String? {
            var st = stat()
            return lstat(url.path, &st) == 0 ? "\(st.st_dev)/\(st.st_ino)" : nil
        }
        func isThere(_ url: URL) -> Bool { number(url) != nil }
        // An earlier step could not put its item there: what is there is another one (by its number too: "a.txt" can be "A.txt").
        let unfilled = missed.compactMap(\.to)
        func isOther(_ u: URL) -> Bool { unfilled.contains { $0.path == u.path || isThere(u) && number($0) == number(u) } }
        // A folder that still holds an item that could not go back stays with it ("New Folder with Selection").
        let left = missed.map(\.url).filter(isThere)
        func holdsLeft(_ url: URL) -> Bool { left.contains { $0.path.hasPrefix(url.path + "/") } }
        @discardableResult func attempt(_ url: URL, to: URL?, _ work: () throws -> Void) -> Bool {
            let name = url.lastPathComponent
            do {
                guard isThere(url) else { throw FileOps.Failure(message: String(localized: "“\(name)” can’t be found.")) }
                try work()
                return true
            } catch {
                let why = error.localizedDescription
                missed.append((url, to, why.contains(name) ? why : name + ": " + why))
                return false
            }
        }
        switch self {
        case .moves(let pairs):
            var done: [(from: URL, to: URL)] = [], stuck = false
            let taken = unfilled.filter(isThere)
            for p in pairs where !isOther(p.from) && !holdsLeft(p.from) {
                // its folder could not come back because another one has the name: it does not go into that one
                if taken.contains(where: { p.to.path.hasPrefix($0.path + "/") }) { continue }
                // (the step that was to bring it here failed, and has been told)
                if missed.contains(where: { $0.to?.path == p.from.path }) && !isThere(p.from) { continue }
                if attempt(p.from, to: p.to, {
                    try fm.createDirectory(at: p.to.deletingLastPathComponent(), withIntermediateDirectories: true)
                    try fm.moveItem(at: p.from, to: p.to)
                }) {
                    done.append((from: p.to, to: p.from))
                    // (a later step may start there again)
                    for i in missed.indices { if let to = missed[i].to, number(to) == number(p.to) { missed[i].to = nil } }
                } else if let old = done.last(where: { $0.from.path == p.from.path })?.to {
                    // Stuck under a temporary name of a bulk rename: it is told by the name the user knows, and all of them
                    // get their old names back.
                    stuck = true
                    let why = missed.removeLast().why
                    let known = why.replacingOccurrences(of: p.from.lastPathComponent, with: old.lastPathComponent)
                    missed.append((old, p.to, known))
                }
            }
            guard stuck else { return .moves(done.reversed()) }
            return .moves(done.reversed().filter { p in !attempt(p.from, to: p.to) { try fm.moveItem(at: p.from, to: p.to) } })
        case .trash(let urls):
            var back: [(from: URL, to: URL)] = []
            for u in urls where !isOther(u) && !holdsLeft(u) {
                attempt(u, to: nil) {
                    var out: NSURL?
                    try fm.trashItem(at: u, resultingItemURL: &out)
                    if let t = out as URL? { back.append((from: t, to: u)) }
                }
            }
            TrashBin.remember(back)
            return .moves(back)
        case .group(let ops):
            var inverses: [FileOp] = []
            for op in ops { inverses.append(op.perform(&missed)) }
            return .group(inverses.reversed())
        }
    }

    /// Folders whose listings change when this operation runs.
    var affectedFolders: [URL] {
        switch self {
        case .moves(let pairs):
            pairs.flatMap { [$0.from.deletingLastPathComponent(), $0.to.deletingLastPathComponent()] }
        case .trash(let urls):
            urls.map { $0.deletingLastPathComponent() }
        case .group(let ops):
            ops.flatMap(\.affectedFolders)
        }
    }
}

/// Undo and redo for the file operations of every window (⌘Z / ⇧⌘Z; the Windows app's
/// Ctrl+Z / Ctrl+Y), through the system's undo manager so Edit says "Undo Rename" and the like.
@MainActor
final class FileUndo: NSObject {
    static let shared = FileUndo()
    let manager: UndoManager = {
        let m = UndoManager()
        m.levelsOfUndo = 50
        m.groupsByEvent = false
        return m
    }()

    /// Records an operation that `undo` takes back; `title` names it ("Rename", "Copy"…).
    func record(_ undo: FileOp, title: String) { record(title: title) { undo } }

    /// The same, with the undo worked out when the user asks for it.
    func record(title: String, undo: @escaping () -> FileOp) {
        manager.beginUndoGrouping()
        manager.registerUndo(withTarget: self) { me in me.run(undo(), title: title) }
        manager.setActionName(title)
        manager.endUndoGrouping()
    }

    private func run(_ op: FileOp, title: String) {
        let (inverse, missed) = op.perform()
        if !inverse.affectedFolders.isEmpty {
            // registered while undoing, this becomes the redo (and the other way round)
            manager.registerUndo(withTarget: self) { me in me.run(inverse, title: title) }
            manager.setActionName(title)
        }
        FileOps.notifyChanged(op.affectedFolders + inverse.affectedFolders)
        let what = manager.isUndoing
            ? String(localized: "Not everything could be undone.") : String(localized: "Not everything could be redone.")
        // (after the undo manager is done with this one; a block of the main queue would keep the
        // lists from refreshing while the message is open)
        RunLoop.main.perform { MainActor.assumeIsolated { Self.tell(missed, title: what) } }
    }

    /// Says which items an operation left as they were, and why.
    static func tell(_ missed: [FileOp.Missed], title: String) {
        guard !missed.isEmpty else { return }
        missed.forEach { Log.write(title + " " + $0.why) }
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = title
        var lines = missed.prefix(10).map(\.why)
        let n = missed.count - lines.count
        if n > 0 { lines.append(String(localized: "…and \(n) more")) }
        alert.informativeText = lines.joined(separator: "\n")
        alert.runModal()
    }
}

// MARK: - conflicts

enum Resolve: Sendable {
    case replace, skip, keepBoth
}

/// "These items already exist" (conflict_dialog.rs): one answer for all of them, replace,
/// skip or keep both, or cancel. Asked from the copy thread, which waits for it.
/// A sheet on the window, never a modal run inside a main-queue block: that holds the
/// main queue until the answer, and the alert could be left ignoring clicks.
@MainActor
enum ConflictDialog {
    static func ask(_ names: [String], from source: URL, to dest: URL, window: NSWindow?, localDrive: Bool, reply: @escaping @MainActor @Sendable (Resolve?) -> Void) {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = names.count == 1
            ? String(localized: "“\(names[0])” already exists in “\(dest.lastPathComponent)”")
            : String(localized: "\(names.count) items already exist in “\(dest.lastPathComponent)”")
        // a network share may have no Trash, and macOS can't be relied on to say so
        // before trying: word both outcomes there
        alert.informativeText = localDrive
            ? String(localized: "\(source.lastPathComponent) → \(dest.lastPathComponent). What is there now goes to the Trash if you replace it.")
            : String(localized: "\(source.lastPathComponent) → \(dest.lastPathComponent). If you replace it, what is there now goes to the Trash, or is kept under a new name if this drive has none.")
        alert.addButton(withTitle: names.count == 1 ? String(localized: "Replace the file") : String(localized: "Replace the files"))
        alert.addButton(withTitle: String(localized: "Keep both"))
        alert.addButton(withTitle: names.count == 1 ? String(localized: "Skip this file") : String(localized: "Skip these files"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        let answered: @MainActor @Sendable (NSApplication.ModalResponse) -> Void = { response in
            switch response {
            case .alertFirstButtonReturn: reply(.replace)
            case .alertSecondButtonReturn: reply(.keepBoth)
            case .alertThirdButtonReturn: reply(.skip)
            default: reply(nil)
            }
        }
        NSApp.activate()
        if let window, window.isVisible, window.attachedSheet == nil {
            window.makeKeyAndOrderFront(nil)
            alert.beginSheetModal(for: window, completionHandler: answered)
        } else {
            // no window to hang it on: still app-modal, but started from the run loop
            RunLoop.main.perform(inModes: [.common]) {
                MainActor.assumeIsolated { answered(alert.runModal()) }
            }
        }
    }
}

/// Carries the dialog's answer back to the waiting copy thread.
private final class ConflictAnswer: @unchecked Sendable {
    var value: Resolve?
    let ready = DispatchSemaphore(value: 0)
}

// MARK: - copy and move

/// A copy or a move with its Status Center card: progress by the byte, speed, time left and
/// Stop. Same-volume moves are renames; copies on APFS are clones where they can be (as
/// Finder does them: instant, no extra space). Runs off the main thread.
final class Transfer: @unchecked Sendable {
    /// The items being written by a copy or a move right now (their paths): they are not
    /// renamed meanwhile, or the copy would go on under the old name (Windows issue 297).
    private static let arrivingLock = NSLock()
    nonisolated(unsafe) private static var arriving: Set<String> = []

    static func stillArriving(_ url: URL) -> Bool {
        arrivingLock.lock()
        defer { arrivingLock.unlock() }
        return arriving.contains(url.standardizedFileURL.path)
    }

    private static func arrive(_ url: URL, _ on: Bool) {
        arrivingLock.lock()
        if on { arriving.insert(url.standardizedFileURL.path) } else { arriving.remove(url.standardizedFileURL.path) }
        arrivingLock.unlock()
    }

    enum Kind: Sendable { case copy, move }

    let kind: Kind
    let sources: [URL]
    let dest: URL
    private let lock = NSLock()
    private var _paused = false
    /// Card › Pause: the copy waits at its next step until resumed (issue 322).
    var paused: Bool {
        get { lock.withLock { _paused } }
        set { lock.withLock { _paused = newValue } }
    }

    private var _cancelled = false
    var cancelled: Bool {
        get { lock.withLock { _cancelled } }
        set { lock.withLock { _cancelled = newValue } }
    }
    private var done: UInt64 = 0
    private var total: UInt64 = 0
    private var cloned: UInt64 = 0
    /// `done` and `total` are items, not bytes (a move on one disk).
    private var inItems = false
    private var lastReport = Date.distantPast
    private var touched: [URL] = []
    /// What takes back what was done, in the order it was done (also after a failure).
    private var undo: [FileOp] = []
    /// The item a failure left incomplete, and its number on the disk.
    private var incomplete: (url: URL, id: String)?

    private func recordTouched(_ url: URL) {
        lock.withLock { touched.append(url) }
    }

    private func takeTouched() -> [URL] {
        lock.withLock {
            let out = touched
            touched = []
            return out
        }
    }

    init(_ kind: Kind, _ sources: [URL], into dest: URL) {
        self.kind = kind
        self.sources = sources
        self.dest = dest
    }

    /// The usual operation for a drop from `sources` into `dest`: a move within one volume, a
    /// copy across volumes, as Finder decides.
    static func defaultKind(_ sources: [URL], into dest: URL) -> Kind {
        func volume(_ u: URL) -> URL? { try? u.resourceValues(forKeys: [.volumeURLKey]).volume }
        let target = volume(dest)
        return sources.allSatisfy { volume($0) == target } ? .move : .copy
    }

    /// Starts it; `finished` gets the new items on the main thread (to select them).
    @MainActor
    func start(window: NSWindow?, finished: @escaping ([URL]) -> Void) {
        let count = sources.count
        // the first name and how many more (Windows issue 296: "3 items" said nothing of what they were)
        let first = sources[0].lastPathComponent
        let what = count == 1 ? first : String(localized: "\(first) + \(count - 1) more")
        let title = kind == .copy
            ? String(localized: "Copying \(what) to \(dest.lastPathComponent)")
            : String(localized: "Moving \(what) to \(dest.lastPathComponent)")
        let card = StatusCenter.shared.add(title: title, folder: dest) { [weak self] in self?.cancelled = true }
        card.pause = { [weak self] on in self?.paused = on }
        // Settings › Advanced › Copying, read once for the whole run
        limit = Double(AppSettings.copyLimit) * 1_000_000
        verify = AppSettings.verifyCopies
        DispatchQueue.global(qos: .userInitiated).async {
            let result = Result { try self.run(card: card, window: window) }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    // (the last report may have come too soon to reach the card)
                    card.update(done: self.done, total: self.total, cloned: self.cloned, inItems: self.inItems)
                    switch result {
                    case .success(let made):
                        if self.cancelled { card.cancelled() } else { card.succeed() }
                        LongWork.finished(title, seconds: Date().timeIntervalSince(card.started))
                        self.recordUndo()
                        FileOps.notifyChanged(self.takeTouched())
                        finished(made)
                    case .failure(let e):
                        card.fail(e.localizedDescription)
                        Log.write(title + ": " + e.localizedDescription)
                        LongWork.finished(title, seconds: Date().timeIntervalSince(card.started), failed: e.localizedDescription)
                        self.recordUndo()
                        FileOps.notifyChanged(self.takeTouched())
                    }
                }
            }
        }
    }

    @MainActor private func recordUndo() {
        guard !undo.isEmpty else { return }
        let title = kind == .copy ? String(localized: "Copy") : String(localized: "Move")
        FileUndo.shared.record(title: title) { [undo, incomplete] in
            var steps = undo
            // another item has the name of the incomplete copy by now: it stays
            if let incomplete, let id = Self.identity(incomplete.url.path), id != incomplete.id { steps.removeLast() }
            // undone last-first: the copies go, then what they replaced comes back
            return .group(steps.reversed())
        }
    }

    private struct Step {
        let source: URL
        var target: URL
        var replace: Bool
    }

    private func run(card: StatusCenter.Card, window: NSWindow?) throws -> [URL] {
        let fm = FileManager.default
        var steps: [Step] = []
        for src in sources {
            let s = src.standardizedFileURL, d = dest.standardizedFileURL
            if FileOps.isInside(d, s) {
                throw FileOps.Failure(message: String(localized: "“\(src.lastPathComponent)” can’t be put inside itself."))
            }
            // moving an item into the folder it is already in does nothing
            if kind == .move && s.deletingLastPathComponent() == d { continue }
            var target = d.appendingPathComponent(s.lastPathComponent)
            // a copy into its own folder is "name - Copy", as on Windows
            if kind == .copy && s.deletingLastPathComponent() == d {
                let ext = s.pathExtension
                target = FileOps.unique(s.deletingPathExtension().lastPathComponent + " - " + String(localized: "Copy"), ext: ext, in: d)
            }
            steps.append(Step(source: s, target: target, replace: false))
        }

        // names already there: one question for all of them
        let clashing = steps.indices.filter { fm.fileExists(atPath: steps[$0].target.path) }
        if !clashing.isEmpty {
            let names = clashing.map { steps[$0].target.lastPathComponent }
            let source = sources[0].deletingLastPathComponent()
            let localDrive = (try? dest.resourceValues(forKeys: [.volumeIsLocalKey]).volumeIsLocal) ?? true
            let box = ConflictAnswer()
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    ConflictDialog.ask(names, from: source, to: self.dest, window: window, localDrive: localDrive) {
                        box.value = $0
                        box.ready.signal()
                    }
                }
            }
            box.ready.wait()
            guard let answer = box.value else {
                cancelled = true
                return []
            }
            for i in clashing.reversed() {
                switch answer {
                case .skip: steps.remove(at: i)
                case .replace: steps[i].replace = true
                case .keepBoth:
                    let t = steps[i].target
                    steps[i].target = FileOps.unique(t.deletingPathExtension().lastPathComponent, ext: t.pathExtension, in: t.deletingLastPathComponent())
                }
            }
        }

        // out of an archive: their links were made elsewhere, and are looked at again here (also after an error or Stop)
        let extracted = steps.filter { ArchiveStore.isScratch($0.source) }.map(\.target.path)
        defer { if !extracted.isEmpty { _ = recheckLinks(dest: dest.standardizedFileURL.path, items: extracted) } }

        // how much there is to do, for the progress
        let sameVolume = kind == .move && Self.defaultKind(steps.map(\.source), into: dest) == .move
        inItems = sameVolume
        total = sameVolume ? UInt64(steps.count) : steps.reduce(0) { $0 + Self.size(of: $1.source) }
        report(card)

        var made: [URL] = []
        var replaced: [URL] = []
        for step in steps {
            waitWhilePaused()
            if cancelled { break }
            if step.replace {
                // what is replaced goes to the Trash, so the undo can bring it back; on a
                // drive without one it is renamed, never deleted
                var out: NSURL?
                do {
                    try fm.trashItem(at: step.target, resultingItemURL: &out)
                } catch let e as CocoaError where e.code == .featureUnsupported {
                    let aside = Self.asideName(for: step.target)
                    try fm.moveItem(at: step.target, to: aside)
                    out = aside as NSURL
                }
                if let t = out as URL? {
                    undo.append(.moves([(from: t, to: step.target)]))
                    replaced.append(t)
                    recordTouched(t.deletingLastPathComponent())
                }
            }
            if sameVolume {
                try fm.moveItem(at: step.source, to: step.target)
                recordTouched(step.source.deletingLastPathComponent())
                recordTouched(step.target.deletingLastPathComponent())
                undo.append(.moves([(from: step.target, to: step.source)]))
                done += 1
                report(card)
            } else {
                // a name taken since the question: the copy must not go into that item, and Undo must not take it away
                guard Self.identity(step.target.path) == nil else {
                    throw FileOps.Failure(message: String(localized: "There is already an item named “\(step.target.lastPathComponent)”."))
                }
                Self.arrive(step.target, true)
                defer { Self.arrive(step.target, false) }
                do {
                    try copy(step.source, to: step.target, card: card)
                    // (whatever "Check copies" says: the source goes only when every file of it is at the destination, its size the same)
                    if kind == .move, !cancelled, !Self.same(step.source, step.target, full: false) {
                        throw FileOps.Failure(message: String(localized: "The copy of “\(step.source.lastPathComponent)” does not match the original."))
                    }
                } catch {
                    // nothing is deleted, because the user may have put something into it by now: Undo moves it to the Trash
                    if let ours, ours == Self.identity(step.target.path) {
                        incomplete = (step.target, ours)
                        undo.append(.trash([step.target]))
                        recordTouched(step.target.deletingLastPathComponent())
                    }
                    throw error
                }
                if cancelled {
                    // Only what this copy wrote is deleted: by now the user may have put something into the new folder, or
                    // another item may have its name (looked at last, because the walk can take a while).
                    if !holdsOthers(step.target.path), wrote(step.target.path) { try? fm.removeItem(at: step.target) }
                    break
                }
                recordTouched(step.target.deletingLastPathComponent())
                if kind == .move {
                    try fm.removeItem(at: step.source)
                    recordTouched(step.source.deletingLastPathComponent())
                    undo.append(.moves([(from: step.target, to: step.source)]))
                } else {
                    undo.append(.trash([step.target]))
                }
            }
            made.append(step.target)
        }
        return made
    }

    // MARK: replacing

    /// "name (old 2026-12-23).ext" beside the item, numbered if that is taken too.
    private static func asideName(for url: URL) -> URL {
        let day = Date().formatted(.iso8601.year().month().day())
        let stem = url.deletingPathExtension().lastPathComponent
        return FileOps.unique("\(stem) (old \(day))", ext: url.pathExtension, in: url.deletingLastPathComponent())
    }

    // MARK: copying with progress

    /// The numbers of the disk and of the item that has that name (of a link itself); nil: nothing has it.
    private static func identity(_ path: String) -> String? {
        var st = stat()
        return lstat(path, &st) == 0 ? "\(st.st_dev)/\(st.st_ino)" : nil
    }

    /// Whether the file open as `fd` still has that name.
    fileprivate static func isOpen(_ path: String, as fd: Int32) -> Bool {
        var st = stat()
        return fstat(fd, &st) == 0 && identity(path) == "\(st.st_dev)/\(st.st_ino)"
    }

    private static func size(of url: URL) -> UInt64 {
        let keys: Set<URLResourceKey> = [.totalFileAllocatedSizeKey, .fileSizeKey, .isRegularFileKey]
        guard let walker = FileManager.default.enumerator(at: url, includingPropertiesForKeys: Array(keys), options: [], errorHandler: nil) else {
            return UInt64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        }
        var total = UInt64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        for case let u as URL in walker {
            total += UInt64((try? u.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        }
        return total
    }

    /// Bytes of the file being copied, as copyfile last reported them.
    fileprivate var fileDone: UInt64 = 0
    fileprivate weak var currentCard: StatusCenter.Card?

    /// Advanced › Copy speed limit (bytes a second, 0 none) and Check copies.
    private var limit: Double = 0
    private var verify = "off"
    private var began = Date()
    private var copied: UInt64 = 0

    /// While paused, the copy waits here (the speed limit's clock waits with it).
    private func waitWhilePaused() {
        guard paused else { return }
        let from = Date()
        while paused && !cancelled { usleep(100_000) }
        began = began.addingTimeInterval(Date().timeIntervalSince(from))
    }

    fileprivate func progressed(_ bytes: UInt64) -> Bool {
        waitWhilePaused()
        if bytes >= fileDone {
            done += bytes - fileDone
            copied += bytes - fileDone
        }
        fileDone = bytes
        if limit > 0 {
            // ahead of the limit: wait until the clock catches up with the bytes
            let due = Double(copied) / limit, now = Date().timeIntervalSince(began)
            if due > now { usleep(useconds_t(min(due - now, 1) * 1_000_000)) }
        }
        if let card = currentCard { report(card) }
        return !cancelled
    }

    fileprivate func nextFile() { fileDone = 0 }

    /// copyfile deletes a file it could not finish.
    fileprivate func lostFile() {
        done -= fileDone
        fileDone = 0
    }

    /// A cloned file has arrived, but nothing was written for it: the speed limit leaves it out.
    fileprivate func clonedFile(_ bytes: UInt64) -> Bool {
        waitWhilePaused()
        done += bytes
        cloned += bytes
        if bytes > 0, let card = currentCard { report(card) }
        return !cancelled
    }

    /// The first item copyfile could not copy (its path and why), set from the status callback (issue 712).
    fileprivate var failure: (path: String, code: Int32)?

    fileprivate func failed(_ path: String, _ code: Int32) {
        if failure == nil { failure = (path, code) }
    }

    /// The item the running copy made at its target: the first one copyfile finished (a folder before its items).
    private var ours: String?

    fileprivate func made(_ path: String) {
        if ours == nil { ours = Self.identity(path) }
    }

    /// What the running copy wrote (see `mark`): Stop deletes nothing else.
    private var written: Set<String> = []

    fileprivate func finished(_ path: String) {
        if let mark = Self.mark(path) { written.insert(mark) }
    }

    private func wrote(_ path: String) -> Bool { Self.mark(path).map(written.contains) ?? false }

    /// An item as it is now: its number on the disk, and for a file its size and date too, so that a changed one is another one.
    /// (An empty file goes without the number, because exFAT and FAT32 give it another one later.)
    private static func mark(_ path: String) -> String? {
        var st = stat()
        guard let id = identity(path), lstat(path, &st) == 0 else { return nil }
        if st.st_mode & S_IFMT == S_IFDIR { return id }
        return "\(st.st_size > 0 ? id : "")/\(st.st_size)/\(st.st_mtimespec.tv_sec).\(st.st_mtimespec.tv_nsec)"
    }

    private func copy(_ src: URL, to dst: URL, card: StatusCenter.Card) throws {
        currentCard = card
        written = []
        nextFile()
        failure = nil
        ours = nil
        let state = copyfile_state_alloc()
        defer { copyfile_state_free(state) }
        let ctx = Unmanaged.passUnretained(self).toOpaque()
        copyfile_state_set(state, UInt32(COPYFILE_STATE_STATUS_CB), unsafeBitCast(transferCallback, to: UnsafeRawPointer.self))
        copyfile_state_set(state, UInt32(COPYFILE_STATE_STATUS_CTX), ctx)
        let flags = copyfile_flags_t(COPYFILE_ALL | COPYFILE_RECURSIVE | COPYFILE_CLONE | COPYFILE_NOFOLLOW_SRC)
        // a limit means bytes are really written: no clone (which includes COPYFILE_EXCL: overwrite nothing)
        let limited = flags & ~copyfile_flags_t(COPYFILE_CLONE) | copyfile_flags_t(COPYFILE_EXCL)
        let rc = copyfile(src.path, dst.path, state, limit > 0 ? limited : flags)
        let code = errno
        // An item copyfile could not copy stops the whole copy (the callback says COPYFILE_QUIT): a move must never go on to remove a
        // source that has no whole copy (issue 712: a file it could not read was skipped, the move was "Done" and the file was gone).
        if let f = failure, !cancelled {
            let name = URL(fileURLWithPath: f.path).lastPathComponent
            throw FileOps.Failure(message: String(localized: "“\(name)” could not be copied: \(String(cString: strerror(f.code)))"))
        }
        if rc != 0 && !cancelled {
            throw FileOps.Failure(message: String(localized: "“\(src.lastPathComponent)” could not be copied: \(String(cString: strerror(code)))"))
        }
        if !cancelled, verify != "off", !Self.same(src, dst, full: verify == "full") {
            throw FileOps.Failure(message: String(localized: "The copy of “\(src.lastPathComponent)” does not match the original."))
        }
    }

    /// Check copies: every file's size (and date: fast) or content (full) against the original.
    private static func same(_ a: URL, _ b: URL, full: Bool) -> Bool {
        let fm = FileManager.default
        // a link is compared as a link, by where it points: reading through it fails for a link to nothing
        func sameLink(_ x: URL, _ y: URL) -> Bool? {
            guard let tx = try? fm.destinationOfSymbolicLink(atPath: x.path) else { return nil }
            return (try? fm.destinationOfSymbolicLink(atPath: y.path)) == tx
        }
        if let link = sameLink(a, b) { return link }
        var pairs: [(URL, URL)] = [(a, b)]
        if (try? a.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
            // the walk's own relative paths: the URLs it gives start /private/var where `a` may say /var, and a link to
            // nothing can't be standardized back, so its counterpart in `b` was looked for in the wrong place
            guard let walker = fm.enumerator(atPath: a.path) else { return false }
            pairs = []
            for case let rel as String in walker {
                let x = a.appendingPathComponent(rel)
                if (try? x.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true { continue }
                pairs.append((x, b.appendingPathComponent(rel)))
            }
        }
        for (x, y) in pairs {
            if let link = sameLink(x, y) {
                guard link else { return false }
                continue
            }
            let vx = try? x.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
            let vy = try? y.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
            guard let vx, let vy, vx.fileSize == vy.fileSize else { return false }
            if full {
                guard let hx = try? FileHandle(forReadingFrom: x), let hy = try? FileHandle(forReadingFrom: y) else { return false }
                defer { try? hx.close(); try? hy.close() }
                while true {
                    let dx = (try? hx.read(upToCount: 1 << 20)) ?? Data(), dy = (try? hy.read(upToCount: 1 << 20)) ?? Data()
                    if dx != dy { return false }
                    if dx.isEmpty { break }
                }
            } else if let mx = vx.contentModificationDate, let my = vy.contentModificationDate, abs(mx.timeIntervalSince(my)) > 2 {
                return false
            }
        }
        return true
    }

    /// Whether something in a stopped copy was put there or changed by now (or can't be read).
    private func holdsOthers(_ path: String) -> Bool {
        var st = stat()
        guard wrote(path), lstat(path, &st) == 0 else { return true }
        guard st.st_mode & S_IFMT == S_IFDIR else { return false }
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: path) else { return true }
        return names.contains { holdsOthers(path + "/" + $0) }
    }

    /// At most ten updates a second reach the card.
    private func report(_ card: StatusCenter.Card) {
        let now = Date()
        guard now.timeIntervalSince(lastReport) >= 0.1 || done >= total else { return }
        lastReport = now
        let (d, t, c, items) = (done, total, cloned, inItems)
        DispatchQueue.main.async { MainActor.assumeIsolated { card.update(done: d, total: t, cloned: c, inItems: items) } }
    }
}

/// copyfile's status callback: progress inside a file, and the start of the next one.
private let transferCallback: @convention(c) (Int32, Int32, copyfile_state_t?, UnsafePointer<CChar>?, UnsafePointer<CChar>?, UnsafeMutableRawPointer?) -> Int32 = {
    what, stage, state, src, dst, ctx in
    guard let ctx else { return COPYFILE_CONTINUE }
    let transfer = Unmanaged<Transfer>.fromOpaque(ctx).takeUnretainedValue()
    // When a file fails in the middle (a full disk), copyfile deletes what has its name. If that is another item by now, an empty
    // name makes it delete nothing (nil is refused).
    if stage == COPYFILE_ERR && what == COPYFILE_COPY_DATA, let state, let dst {
        let code = errno
        var fd: Int32 = -1
        copyfile_state_get(state, UInt32(COPYFILE_STATE_DST_FD), &fd)
        if !Transfer.isOpen(String(cString: dst), as: fd) { copyfile_state_set(state, UInt32(COPYFILE_STATE_DST_FILENAME), "") }
        errno = code
    }
    // an item that could not be copied stops the copy: COPYFILE_CONTINUE here meant "skip it" to copytree, which then returned success.
    // (Not for extended attributes: a disk that keeps none, such as exFAT, must still take the file itself.)
    if stage == COPYFILE_ERR && what != COPYFILE_COPY_XATTR {
        transfer.failed(src.map { String(cString: $0) } ?? "", errno)
        if what == COPYFILE_RECURSE_FILE { transfer.lostFile() }
        return COPYFILE_QUIT
    }
    if let dst, stage == COPYFILE_FINISH, what == COPYFILE_RECURSE_FILE || what == COPYFILE_RECURSE_DIR {
        transfer.made(String(cString: dst))
        transfer.finished(String(cString: dst))
    }
    if what == COPYFILE_RECURSE_FILE && stage == COPYFILE_START { transfer.nextFile() }
    // copyfile reports no progress for a clone
    if what == COPYFILE_RECURSE_FILE && stage == COPYFILE_FINISH, let state, let src {
        var cloned = false
        var st = stat()
        copyfile_state_get(state, UInt32(COPYFILE_STATE_WAS_CLONED), &cloned)
        if cloned && lstat(src, &st) == 0 {
            return transfer.clonedFile(UInt64(max(st.st_size, 0))) ? COPYFILE_CONTINUE : COPYFILE_QUIT
        }
    }
    if what == COPYFILE_COPY_DATA && stage == COPYFILE_PROGRESS, let state {
        var copied: off_t = 0
        copyfile_state_get(state, UInt32(COPYFILE_STATE_COPIED), &copied)
        if transfer.progressed(UInt64(max(copied, 0))) { return COPYFILE_CONTINUE }
        guard let dst else { return COPYFILE_QUIT }
        // copyfile now deletes what has this file's name. If that is another item by now, an empty name makes it delete nothing
        // (nil is refused).
        var fd: Int32 = -1
        copyfile_state_get(state, UInt32(COPYFILE_STATE_DST_FD), &fd)
        if Transfer.isOpen(String(cString: dst), as: fd) {
            transfer.finished(String(cString: dst))
        } else {
            copyfile_state_set(state, UInt32(COPYFILE_STATE_DST_FILENAME), "")
        }
        return COPYFILE_QUIT
    }
    return COPYFILE_CONTINUE
}
