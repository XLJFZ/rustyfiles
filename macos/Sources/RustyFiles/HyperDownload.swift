import AppKit

/// rustyfiles' side of HyperDownload, the download manager add-on (rf-app hyperdownload.rs). The
/// add-on is a program of its own: rustyfiles starts it when a download is asked for
/// (`serve --data <dir> --downloads <dir>`), finds its port and secret in its rpc.json and speaks
/// aria2's JSON-RPC to it on 127.0.0.1. A download is a card of the Status Center, like a copy:
/// its bytes, its speed, and cancel. A torrent's files are chosen in a dialog first.
enum HyperDownload {
    static let id = "hyperdownload"

    /// Where the add-on keeps its lists, its torrent session and rpc.json.
    static var dataDir: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("rustyfiles", isDirectory: true).appendingPathComponent("hyperdownload", isDirectory: true)
    }

    static var isInstalled: Bool { Addons.installed(id) != nil }

    // MARK: the browser extension (HyperDownload's register.rs, rf-app hyperdownload.rs)

    /// The name the extension asks its host by, and the extension's ids: unpacked, and the
    /// Chrome Web Store's; Firefox's by its own id.
    static let hostName = "com.gelenmedya.hyperdownload"
    static let extensionIds = ["pbnficneolckhnkmpagjimjbhjahcepa", "leelanjmdoobhhnljlciednenkgkbjjd"]
    static let firefoxId = "hyperdownload@gelenmedya"

    /// Where each browser looks for its hosts (under Application Support): Chrome, Edge, Brave,
    /// Chromium, Vivaldi, Arc; Firefox last. Only browsers that are there get one.
    private static let browsers: [(dir: String, firefox: Bool)] = [
        ("Google/Chrome", false), ("Microsoft Edge", false), ("BraveSoftware/Brave-Browser", false),
        ("Chromium", false), ("Vivaldi", false), ("Arc/User Data", false), ("Mozilla", true),
    ]

    /// After the add-on is installed, and at each start: the host's own settings beside the
    /// program (host.json: its data folder and where downloads go) and the browsers' host
    /// manifests pointing at it, so the extension's "Download with HyperDownload" reaches it.
    nonisolated static func registerBrowserHost() {
        guard let program = Addons.installed(id)?.program else { return }
        let fm = FileManager.default
        let downloads = fm.urls(for: .downloadsDirectory, in: .userDomainMask)[0]
        let host: [String: Any] = ["data": dataDir.path, "downloads": downloads.path]
        if let d = try? JSONSerialization.data(withJSONObject: host, options: [.prettyPrinted, .withoutEscapingSlashes]) {
            try? d.write(to: program.deletingLastPathComponent().appendingPathComponent("host.json"), options: .atomic)
        }
        let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        for b in browsers {
            let base = support.appendingPathComponent(b.dir, isDirectory: true)
            guard fm.fileExists(atPath: base.path) else { continue }
            let hosts = base.appendingPathComponent("NativeMessagingHosts", isDirectory: true)
            try? fm.createDirectory(at: hosts, withIntermediateDirectories: true)
            var manifest: [String: Any] = ["name": hostName, "description": "HyperDownload, the download manager of rustyfiles", "path": program.path, "type": "stdio"]
            if b.firefox {
                manifest["allowed_extensions"] = [firefoxId]
            } else {
                manifest["allowed_origins"] = extensionIds.map { "chrome-extension://\($0)/" }
            }
            if let d = try? JSONSerialization.data(withJSONObject: manifest, options: [.prettyPrinted, .withoutEscapingSlashes]) {
                try? d.write(to: hosts.appendingPathComponent(hostName + ".json"), options: .atomic)
            }
        }
    }

    /// The add-on removed: the browsers' manifests go with it.
    nonisolated static func unregisterBrowserHost() {
        let fm = FileManager.default
        let support = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        for b in browsers {
            try? fm.removeItem(at: support.appendingPathComponent(b.dir).appendingPathComponent("NativeMessagingHosts").appendingPathComponent(hostName + ".json"))
        }
    }

    /// A running HyperDownload: its address and secret.
    struct Rpc: Sendable {
        let port: Int
        let token: String

        /// One JSON-RPC call; the secret goes first, as aria2 wants it. Blocks.
        func call(_ method: String, _ params: [Any] = []) throws -> Any? {
            let body: [String: Any] = ["jsonrpc": "2.0", "id": 1, "method": method, "params": ["token:\(token)"] + params]
            var request = URLRequest(url: URL(string: "http://127.0.0.1:\(port)/jsonrpc")!, timeoutInterval: 10)
            request.httpMethod = "POST"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONSerialization.data(withJSONObject: body)
            let done = DispatchSemaphore(value: 0)
            nonisolated(unsafe) var answer: Result<Data, Error> = .failure(URLError(.unknown))
            URLSession.shared.dataTask(with: request) { data, _, error in
                answer = data.map { .success($0) } ?? .failure(error ?? URLError(.badServerResponse))
                done.signal()
            }.resume()
            done.wait()
            let json = try JSONSerialization.jsonObject(with: try answer.get()) as? [String: Any] ?? [:]
            if let e = json["error"] as? [String: Any] {
                throw FileOps.Failure(message: e["message"] as? String ?? "error")
            }
            return json["result"]
        }
    }

    private static func readRpc() -> Rpc? {
        guard let data = try? Data(contentsOf: dataDir.appendingPathComponent("rpc.json")),
            let v = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            let port = v["port"] as? Int, let token = v["token"] as? String
        else { return nil }
        return Rpc(port: port, token: token)
    }

    private static func answers(_ r: Rpc) -> Bool { (try? r.call("aria2.getVersion")) != nil }

    /// The add-on when it is running; never started from here (the Downloads page only looks).
    nonisolated static func running() -> Rpc? { readRpc().flatMap { answers($0) ? $0 : nil } }

    /// The running add-on, started first when it is not running. Blocks (up to ~15 s the first
    /// time): off the main thread.
    static func connect() throws -> Rpc {
        if let r = readRpc(), answers(r) { return r }
        guard let program = Addons.program(id) else {
            throw FileOps.Failure(message: String(localized: "HyperDownload is not installed: Settings › Add-ons installs it."))
        }
        let fm = FileManager.default
        try? fm.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try? fm.removeItem(at: dataDir.appendingPathComponent("rpc.json"))
        let downloads = fm.urls(for: .downloadsDirectory, in: .userDomainMask).first ?? dataDir
        let p = Process()
        p.executableURL = program
        p.arguments = ["serve", "--data", dataDir.path, "--downloads", downloads.path]
        p.standardInput = FileHandle.nullDevice
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        // it goes on with its downloads when rustyfiles quits
        try p.run()
        let until = Date().addingTimeInterval(15)
        while Date() < until {
            Thread.sleep(forTimeInterval: 0.15)
            if let r = readRpc(), answers(r) { return r }
        }
        throw FileOps.Failure(message: String(localized: "HyperDownload did not start."))
    }

    /// Whether a text is a link HyperDownload takes (http, https, magnet).
    static func isLink(_ text: String) -> Bool {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return (t.hasPrefix("http://") || t.hasPrefix("https://") || t.hasPrefix("magnet:?")) && !t.contains(where: \.isWhitespace)
    }

    /// The name a link's download is shown under before the server has said.
    static func label(of url: String) -> String {
        if url.hasPrefix("magnet:") {
            let dn = url.split(whereSeparator: { $0 == "?" || $0 == "&" }).first { $0.hasPrefix("dn=") }
            return dn.map { String($0.dropFirst(3)).replacingOccurrences(of: "+", with: " ").removingPercentEncoding ?? String($0.dropFirst(3)) } ?? "magnet"
        }
        let noQuery = url.split(whereSeparator: { $0 == "?" || $0 == "#" }).first.map(String.init) ?? url
        return noQuery.split(separator: "/").last.map(String.init) ?? url
    }

    // MARK: asking

    /// "Download from a link…": a link (one on the clipboard is filled in), into `dir`.
    @MainActor
    static func askLink(into dir: URL, window: NSWindow?) {
        let alert = NSAlert()
        alert.messageText = String(localized: "Download from a link")
        alert.informativeText = String(localized: "The file is downloaded into this folder: \(dir.path)")
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 380, height: 24))
        field.placeholderString = "https://… / magnet:?…"
        if let clip = NSPasteboard.general.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines), isLink(clip) { field.stringValue = clip }
        alert.accessoryView = field
        alert.addButton(withTitle: String(localized: "Download"))
        alert.addButton(withTitle: String(localized: "Cancel"))
        alert.window.initialFirstResponder = field
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        let url = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard isLink(url) else {
            let a = NSAlert()
            a.messageText = String(localized: "Type an http, https or magnet link.")
            a.runModal()
            return
        }
        download(.link(url), into: dir)
    }

    /// A link pasted into a folder: whether to download it there.
    @MainActor
    static func offerPastedLink(_ url: String, into dir: URL) {
        let a = NSAlert()
        a.messageText = String(localized: "Download the link into this folder?")
        a.informativeText = url
        a.addButton(withTitle: String(localized: "Download"))
        a.addButton(withTitle: String(localized: "Cancel"))
        if a.runModal() == .alertFirstButtonReturn { download(.link(url), into: dir) }
    }

    /// A torrent's files with check boxes, the suggested ones ticked; nil: cancelled.
    @MainActor
    static func chooseFiles(name: String, files: [(String, UInt64)], suggested: [Int]) -> [Int]? {
        let a = NSAlert()
        a.messageText = name
        a.informativeText = String(localized: "Choose the files to download")
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.alignment = .leading
        let boxes = files.enumerated().map { i, f in
            let b = NSButton(checkboxWithTitle: "\(f.0)  (\(formatSize(bytes: f.1)))", target: nil, action: nil)
            b.state = suggested.contains(i) ? .on : .off
            b.lineBreakMode = .byTruncatingMiddle
            return b
        }
        boxes.forEach(stack.addArrangedSubview)
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 460, height: min(CGFloat(files.count) * 22 + 8, 320)))
        stack.frame = NSRect(x: 0, y: 0, width: 440, height: CGFloat(files.count) * 22)
        scroll.documentView = stack
        scroll.hasVerticalScroller = true
        a.accessoryView = scroll
        a.addButton(withTitle: String(localized: "Download"))
        a.addButton(withTitle: String(localized: "Cancel"))
        while true {
            guard a.runModal() == .alertFirstButtonReturn else { return nil }
            let chosen = boxes.indices.filter { boxes[$0].state == .on }
            if !chosen.isEmpty { return chosen }
            a.informativeText = String(localized: "Choose at least one file")
        }
    }

    // MARK: downloading

    enum Source: Sendable {
        case link(String)
        case torrentFile(URL)
    }

    /// Whether a download (its `aria2.tellStatus`) brings nothing in for now: paused, also from the Downloads page or in
    /// the add-on's own window, or a finished torrent that goes on uploading, which the add-on calls "active" too.
    static func rests(_ v: [String: Any]) -> Bool {
        v["status"] as? String == "paused" || v["hdSeeding"] as? Bool == true
    }

    /// Downloads into `dir` as a card of the Status Center.
    @MainActor
    static func download(_ source: Source, into dir: URL) {
        let label: String = switch source {
        case .link(let u): label(of: u)
        case .torrentFile(let f): f.deletingPathExtension().lastPathComponent
        }
        final class Flag: @unchecked Sendable { var cancelled = false; var paused = false }
        let flag = Flag()
        let card = StatusCenter.shared.add(title: String(localized: "Downloading: \(label)"), folder: dir, cancel: { flag.cancelled = true })
        card.pause = { on in flag.paused = on }
        DownloadsHistory.add(label: label, folder: dir)
        Task.detached(priority: .utility) {
            func update(_ body: @escaping @MainActor () -> Void) { DispatchQueue.main.async { MainActor.assumeIsolated(body) } }
            do {
                let rpc = try connect()
                let options: [String: Any] = ["dir": dir.path]
                let gidAny: Any? = switch source {
                case .link(let u): try rpc.call("aria2.addUri", [[u], options])
                case .torrentFile(let f): try rpc.call("aria2.addTorrent", [try Data(contentsOf: f).base64EncodedString(), [String](), options])
                }
                let gid = gidAny as? String ?? ""
                var asked = false
                var paused = false
                var offered = false
                while true {
                    Thread.sleep(forTimeInterval: 0.3)
                    if flag.cancelled {
                        _ = try? rpc.call("aria2.remove", [gid])
                        _ = try? rpc.call("aria2.removeDownloadResult", [gid])
                        update { card.cancelled() }
                        return
                    }
                    if flag.paused != paused {
                        paused = flag.paused
                        _ = try? rpc.call(paused ? "aria2.pause" : "aria2.unpause", [gid])
                    }
                    let answer: Any?
                    do {
                        answer = try rpc.call("aria2.tellStatus", [gid])
                    } catch let e as FileOps.Failure where e.message.lowercased() == "no such download" {
                        // cancelled in the add-on's own window and taken off its list before this looked
                        // again: the card went on "downloading" for ever (issue 7580)
                        update { card.cancelled() }
                        return
                    } catch {
                        // (closed, perhaps for good: that must not keep the Mac awake)
                        update { card.setResting(true) }
                        continue
                    }
                    guard let v = answer as? [String: Any] else { continue }
                    func num(_ k: String) -> UInt64 { UInt64(v[k] as? String ?? "") ?? 0 }
                    let status = v["status"] as? String ?? ""
                    let (done, total) = (num("completedLength"), num("totalLength"))
                    let resting = rests(v)
                    update {
                        card.setResting(resting)
                        card.update(done: done, total: max(total, done))
                    }
                    // a torrent whose file list waits for the user's choice
                    if status == "waiting", v["hdChoice"] as? Bool == true, !asked {
                        asked = true
                        let all = (try? rpc.call("hd.choices")) as? [[String: Any]] ?? []
                        if let c = all.first(where: { $0["gid"] as? String == gid }) {
                            let files = (c["files"] as? [[String: Any]] ?? []).map { ($0["path"] as? String ?? "", UInt64($0["length"] as? String ?? "") ?? 0) }
                            let suggested = (c["suggested"] as? [String] ?? []).compactMap { Int($0) }.filter { $0 > 0 }.map { $0 - 1 }
                            let name = c["name"] as? String ?? label
                            let answer = DispatchQueue.main.sync { MainActor.assumeIsolated { chooseFiles(name: name, files: files, suggested: suggested) } }
                            guard let answer else {
                                _ = try? rpc.call("aria2.remove", [gid])
                                update { card.cancelled() }
                                return
                            }
                            _ = try rpc.call("hd.choose", [gid, answer.map { String($0 + 1) }])
                        }
                        continue
                    }
                    // a torrent's video can be watched while it downloads, from the add-on's local
                    // stream (rf-app hyperdownload.rs): the card gets a Watch button
                    if !offered, status == "active", v["hdKind"] as? String == "torrent",
                        let main = Int(v["hdMainFile"] as? String ?? ""),
                        let files = v["files"] as? [[String: Any]], main >= 1, main <= files.count,
                        let path = files[main - 1]["path"] as? String, StreamPlayer.canWatch(path),
                        // (by the id it has now: a torrent whose files were chosen is given a new one, and
                        // the stream is not found under the old)
                        let stream = (try? rpc.call("hd.streamUrl", [v["gid"] as? String ?? gid, String(main)])) as? String,
                        let streamURL = URL(string: stream)
                    {
                        offered = true
                        let name = (path as NSString).lastPathComponent
                        update { card.watch = { StreamPlayer.play(streamURL, name: name) } }
                    }
                    if status == "complete" {
                        // the name it came under (a torrent's folder or file, a link's file) for
                        // the Downloads page's finished list
                        let torrentName = (v["bittorrent"] as? [String: Any]).flatMap { ($0["info"] as? [String: Any])?["name"] as? String }
                        let filePath = (v["files"] as? [[String: Any]])?.first?["path"] as? String
                        let finalName = v["hdKind"] as? String == "torrent" ? torrentName : filePath.map { ($0 as NSString).lastPathComponent }
                        let size = max(total, done)
                        _ = try? rpc.call("aria2.removeDownloadResult", [gid])
                        update {
                            card.watch = nil
                            card.succeed()
                            DownloadsHistory.finish(label: label, folder: dir, name: finalName, size: size)
                        }
                        return
                    }
                    if status == "error" || status == "removed" {
                        let message = v["errorMessage"] as? String ?? String(localized: "The download stopped.")
                        update { card.watch = nil; card.fail(message) }
                        return
                    }
                }
            } catch {
                let message = error.localizedDescription
                update { card.fail(message) }
            }
        }
    }
}

/// The downloads asked for here, newest first (rf-app hd_history.rs), for the Downloads page.
@MainActor
enum DownloadsHistory {
    struct Entry: Codable {
        var label: String
        var folder: String
        var started: Date
        var finished: Date?
        /// The size it came to (entries from before 1.1.7 have none).
        var size: UInt64?

        var file: URL { URL(fileURLWithPath: folder).appendingPathComponent(label) }
    }

    private static let key = "downloadsHistory"

    static var all: [Entry] {
        get { (UserDefaults.standard.data(forKey: key)).flatMap { try? JSONDecoder().decode([Entry].self, from: $0) } ?? [] }
        set { UserDefaults.standard.set(try? JSONEncoder().encode(Array(newValue.prefix(200))), forKey: key) }
    }

    static func add(label: String, folder: URL) {
        all = [Entry(label: label, folder: folder.path, started: Date())] + all
    }

    /// The download ended: under the name it came to, when the add-on said one.
    static func finish(label: String, folder: URL, name: String? = nil, size: UInt64? = nil) {
        var list = all
        if let i = list.firstIndex(where: { $0.label == label && $0.folder == folder.path && $0.finished == nil }) {
            list[i].finished = Date()
            if let name, !name.isEmpty { list[i].label = name }
            list[i].size = size
            all = list
        }
    }

    static func clear() { all = [] }

    /// Drops one entry (the Downloads page's ×).
    static func forget(_ e: Entry) {
        all = all.filter { !($0.label == e.label && $0.folder == e.folder && $0.started == e.started) }
    }
}
