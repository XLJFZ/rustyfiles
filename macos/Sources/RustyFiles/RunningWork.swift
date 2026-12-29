import AppKit

/// A copy or a move that is going on: quitting asks about it and lets it clean up (`Quit`).
final class RunningWork: @unchecked Sendable {
    private static let lock = NSLock()
    nonisolated(unsafe) private static var all: [RunningWork] = []

    static var current: [RunningWork] { lock.withLock { all } }

    let title: String
    private let stopWork: @Sendable () -> Void

    /// `stop`: asks it to end; called on any thread, maybe more than once. The work itself calls
    /// `end` when nothing half-made is left of it, on its own thread (the main one may be waiting).
    init(_ title: String, stop: @escaping @Sendable () -> Void) {
        self.title = title
        stopWork = stop
        Self.lock.withLock { Self.all.append(self) }
    }

    func stop() { stopWork() }

    func end() { Self.lock.withLock { Self.all.removeAll { $0 === self } } }
}

/// Quitting (⌘Q, a logout, "Restart to update") while a copy or a move runs: asked first, then the work
/// is stopped and given a moment to take away what it left half-made.
@MainActor
enum Quit {
    /// How long the clean-up is waited for: a stop takes well under a second, and a server that
    /// does not answer must not keep the app open.
    static var patience: TimeInterval = 5
    /// The self-test's answer to the question (true: stop and quit).
    static var answer: (([String]) -> Bool)?

    /// The answer was yes, and the update waits for this program to end: not asked again, also when some work did not end.
    static var settled = false

    /// Calls `then` with whether to go on quitting: nothing runs, or it was stopped.
    static func stopWork(then: @escaping @MainActor (Bool) -> Void) {
        // (from the run loop, never from inside a block of the main queue: see ConflictDialog)
        later {
            let running = RunningWork.current
            guard !running.isEmpty else { return then(true) }
            guard ask(running.map(\.title)) else { return then(false) }
            wait(until: Date().addingTimeInterval(patience), then: then)
        }
    }

    private static func wait(until deadline: Date, then: @escaping @MainActor (Bool) -> Void) {
        let left = RunningWork.current
        if left.isEmpty || Date() >= deadline {
            left.forEach { Log.write("quit while still running: " + $0.title) }
            return then(true)
        }
        left.forEach { $0.stop() }
        let t = Timer(timeInterval: 0.1, repeats: false) { _ in MainActor.assumeIsolated { wait(until: deadline, then: then) } }
        for mode in modes { RunLoop.main.add(t, forMode: mode) }
    }

    /// (AppKit waits for the answer to `terminateLater` in the modal panel mode)
    private static let modes: [RunLoop.Mode] = [.common, .modalPanel]

    private static func later(_ work: @escaping @MainActor () -> Void) {
        RunLoop.main.perform(inModes: modes) { MainActor.assumeIsolated(work) }
    }

    private static func ask(_ titles: [String]) -> Bool {
        if let answer { return answer(titles) }
        let a = NSAlert()
        a.alertStyle = .warning
        let count = titles.count
        a.messageText = count == 1 ? String(localized: "rustyfiles is still working. Stop and quit?")
            : String(localized: "rustyfiles is still working on \(count) things. Stop them and quit?")
        var lines = Array(titles.prefix(5))
        let n = titles.count - lines.count
        if n > 0 { lines.append(String(localized: "…and \(n) more")) }
        lines.append(String(localized: "What is only half copied is removed; what is done stays."))
        a.informativeText = lines.joined(separator: "\n")
        a.addButton(withTitle: String(localized: "Keep going"))
        a.addButton(withTitle: String(localized: "Stop and Quit"))
        NSApp.activate()
        return a.runModal() == .alertSecondButtonReturn
    }
}
