import Foundation

enum GoogleDriveLink {
    static func item(_ url: URL, cloudStorage: URL = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/CloudStorage")) -> String? {
        guard url.isFileURL else { return nil }
        let item = url.standardizedFileURL
        let root = cloudStorage.standardizedFileURL.pathComponents
        let parts = item.pathComponents
        guard parts.starts(with: root), parts.count > root.count + 1 else { return nil }
        let provider = parts[root.count]
        guard provider == "GoogleDrive" || provider.hasPrefix("GoogleDrive-"),
              let type = try? item.resourceValues(forKeys: [.isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey]),
              type.isSymbolicLink == false else { return nil }

        let prefix: String
        let suffix: String
        if type.isDirectory == true {
            prefix = "https://drive.google.com/drive/"
            suffix = ""
        } else if type.isRegularFile == true {
            let editors = ["gdoc": "document", "gsheet": "spreadsheets", "gslides": "presentation"]
            if let editor = editors[item.pathExtension.lowercased()] {
                prefix = "https://docs.google.com/" + editor + "/"
                suffix = "/edit"
            } else {
                prefix = "https://drive.google.com/file/"
                suffix = "/view"
            }
        } else { return nil }
        let segment = type.isDirectory == true ? "folders/" : "d/"

        // Only ENOATTR means the optional metadata is missing. Other failures must hide the command (#2804).
        guard getxattr(item.path, "user.drive.uncommitted", nil, 0, 0, XATTR_NOFOLLOW) == -1,
              errno == ENOATTR else { return nil }

        var bytes = [UInt8](repeating: 0, count: 8192)
        let count = bytes.withUnsafeMutableBytes {
            getxattr(item.path, "user.drive.item_open_url", $0.baseAddress, $0.count, 0, XATTR_NOFOLLOW)
        }
        if count < 0 {
            // No full link stored: fall back to the bare ID, like the first test build did.
            guard errno == ENOATTR, let id = driveID(item) else { return nil }
            return prefix + segment + id + suffix
        }
        if count == 0 {
            guard let id = driveID(item) else { return nil }
            return prefix + segment + id + suffix
        }
        // A stored link decides on its own: no silent fallback on conflict or corruption.
        guard bytes.prefix(count).allSatisfy({ (33...126).contains($0) }) else { return nil }
        let raw = String(decoding: bytes.prefix(count), as: UTF8.self)
        let path = raw.prefix { $0 != "?" && $0 != "#" }
        guard path.hasPrefix(prefix), path.hasSuffix(suffix),
              URL(string: raw, encodingInvalidCharacters: false) != nil else { return nil }
        var route = path.dropFirst(prefix.count).dropLast(suffix.count)
        if route.hasPrefix("u/") {
            route = route.dropFirst(2)
            let account = route.prefix(while: { $0.isNumber })
            guard !account.isEmpty else { return nil }
            route = route.dropFirst(account.count)
            guard route.first == "/" else { return nil }
            route = route.dropFirst()
        }
        guard route.hasPrefix(segment) else { return nil }
        let id = String(route.dropFirst(segment.count))
        guard isValidID(id) else { return nil }

        var stored = [UInt8](repeating: 0, count: 128)
        let size = stored.withUnsafeMutableBytes {
            getxattr(item.path, "user.drive.id", $0.baseAddress, $0.count, 0, XATTR_NOFOLLOW)
        }
        if size < 0 { return errno == ENOATTR ? raw : nil }
        // Keep the original query, including any resource key and its percent encoding (#2804).
        return stored.prefix(size).elementsEqual(id.utf8) ? raw : nil
    }

    private static func driveID(_ item: URL) -> String? {
        var bytes = [UInt8](repeating: 0, count: 128)
        for key in ["user.drive.id", "com.google.drivefs.item-id", "com.google.drivefs.item-id#S"] {
            let count = bytes.withUnsafeMutableBytes {
                getxattr(item.path, key, $0.baseAddress, $0.count, 0, XATTR_NOFOLLOW)
            }
            guard count >= 10 else { continue }
            let id = String(decoding: bytes.prefix(count), as: UTF8.self)
            if isValidID(id) { return id }
        }
        return nil
    }

    private static func isValidID(_ id: String) -> Bool {
        let bytes = Array(id.utf8)
        return (10...128).contains(bytes.count) && !id.hasPrefix("local-") &&
            bytes.allSatisfy({ (65...90).contains($0) || (97...122).contains($0) || (48...57).contains($0) || $0 == 45 || $0 == 95 })
    }
}
