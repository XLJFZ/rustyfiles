import AppKit

/// An archive being made or extracted: a card in the Status Center with its progress and Stop, as for a copy.
@MainActor
enum ArchiveWork {
    /// Told by the core as it goes (crates/rf-mac/src/archive.rs), on its threads.
    final class Watch: ArchiveWatch, @unchecked Sendable {
        private let lock = NSLock()
        private var stopping = false
        /// Bytes of the archives of the same work that are done, and of the one being done.
        private var before: UInt64 = 0, now: UInt64 = 0
        private var last = Date.distantPast
        private let card: StatusCenter.Card

        fileprivate init(_ card: StatusCenter.Card) { self.card = card }

        func stop() { lock.withLock { stopping = true } }
        func stopped() -> Bool { lock.withLock { stopping } }

        /// At most ten updates a second reach the card.
        func progress(done: UInt64, total: UInt64) {
            let shown: (UInt64, UInt64)? = lock.withLock {
                now = max(total, done)
                guard Date().timeIntervalSince(last) >= 0.1 else { return nil }
                last = Date()
                return (before + done, before + now)
            }
            guard let shown else { return }
            DispatchQueue.main.async { [card] in MainActor.assumeIsolated { card.update(done: shown.0, total: shown.1) } }
        }

        /// The next archive of the same work begins.
        fileprivate func next() {
            lock.withLock {
                before += now
                now = 0
            }
        }
    }

    /// Runs `work` off the main thread. `folder`: where the result goes.
    static func run<T: Sendable>(_ title: String, folder: URL, _ work: @escaping @Sendable (Watch) throws -> T,
                                 done: @escaping (T) -> Void, failed: @escaping (String) -> Void) {
        var watch: Watch?
        let card = StatusCenter.shared.add(title: title, folder: folder) { watch?.stop() }
        let w = Watch(card)
        watch = w
        Task.detached(priority: .userInitiated) {
            let result = Result { try work(w) }
            await MainActor.run {
                var why: String?
                switch result {
                case .success(let v):
                    card.succeed()
                    done(v)
                case .failure where w.stopped():
                    card.cancelled()
                    // (what was extracted by then stays)
                    FileOps.notifyChanged([folder, folder.deletingLastPathComponent()])
                    return
                case .failure(let e):
                    let text = e.localizedDescription
                    why = text
                    Log.write(title + ": " + text)
                    card.fail(text)
                    failed(text)
                }
                LongWork.finished(title, seconds: Date().timeIntervalSince(card.started), failed: why)
            }
        }
    }

    /// "report.pdf" or "report.pdf + 2 more".
    private static func names(_ urls: [URL]) -> String {
        let first = urls.first?.lastPathComponent ?? "", count = urls.count
        return count <= 1 ? first : String(localized: "\(first) + \(count - 1) more")
    }

    /// Packs `urls` into `dest`; `done` gets the archive made (its name may have been taken). It can be undone.
    static func compress(_ urls: [URL], to dest: URL, format: ArchiveFormat, level: UInt32 = 5, password: String? = nil, volumeSize: UInt64? = nil,
                         dictSize: UInt64? = nil, done: @escaping (URL) -> Void, failed: @escaping (String) -> Void) {
        run(String(localized: "Compressing \(names(urls)) to \(dest.lastPathComponent)"), folder: dest.deletingLastPathComponent(), { watch in
            URL(fileURLWithPath: try compressArchive(sources: urls.map(\.path), dest: dest.path, format: format, level: level, password: password,
                                                     volumeSize: volumeSize, dictSize: dictSize, watch: watch))
        }, done: { made in
            FileUndo.shared.record(.trash([made]), title: String(localized: "Compress"))
            done(made)
        }, failed: failed)
    }

    /// Extracts archive files; `one` says where each goes and what is shown for it in the end.
    static func extract(_ urls: [URL], into folder: URL, _ one: @escaping @Sendable (URL) throws -> (dest: String, shown: String),
                        done: @escaping ([String]) -> Void, failed: @escaping (String) -> Void) {
        run(String(localized: "Extracting \(names(urls)) to \(folder.lastPathComponent)"), folder: folder, { watch in
            try urls.map { u in
                let to = try one(u)
                _ = try Archive.open(path: u.path, password: nil).extractWatched(innerPaths: [], dest: to.dest, watch: watch)
                watch.next()
                return to.shown
            }
        }, done: done, failed: failed)
    }
}
