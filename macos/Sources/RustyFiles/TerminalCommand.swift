import AppKit

/// Installs and removes the `rf` and `rustyfiles` shell launchers so folders and files can be
/// opened from Terminal (for example, `rf .` or `rustyfiles ~/Projects`).
@MainActor
enum TerminalCommand {
    static let commandNames = ["rf", "rustyfiles"]
    static let marker = "# rustyfiles-cli"

    enum InstallError: LocalizedError {
        case existingFileConflict(String)
        case noWritableDirectory

        var errorDescription: String? {
            switch self {
            case .existingFileConflict(let path):
                String(localized: "A different file already exists at \(path). Remove or rename it first.")
            case .noWritableDirectory:
                String(localized: "Could not find a writable directory for the terminal commands.")
            }
        }
    }

    nonisolated static var defaultSearchDirectories: [URL] {
        [
            URL(fileURLWithPath: "/usr/local/bin", isDirectory: true),
            FileManager.default.homeDirectoryForCurrentUser
                .appendingPathComponent(".local/bin", isDirectory: true),
        ]
    }

    /// The directory where our managed launchers are currently installed, if any.
    static func installedDirectory(in directories: [URL] = defaultSearchDirectories) -> URL? {
        for dir in directories {
            if commandNames.allSatisfy({ isManagedLauncher(at: dir.appendingPathComponent($0)) }) {
                return dir
            }
        }
        return nil
    }

    static var isInstalled: Bool { installedDirectory() != nil }

    static var statusDetail: String {
        guard let dir = installedDirectory() else {
            return String(localized: "Install the “rf” and “rustyfiles” commands to open folders from Terminal (for example, rf .).")
        }
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let display = dir.path.hasPrefix(home) ? "~" + dir.path.dropFirst(home.count) : dir.path
        if dir.path == "/usr/local/bin" {
            return String(localized: "Installed in \(display). Run rf . or rustyfiles <path> in Terminal.")
        }
        return String(localized: "Installed in \(display). Run rf . or rustyfiles <path> in Terminal (add \(display) to PATH if needed).")
    }

    /// Generates a POSIX shell launcher that resolves relative paths against the caller's `$PWD`
    /// before invoking `open -a` on the RustyFiles app bundle.
    static func scriptContent(appBundlePath: String) -> String {
        let escaped = appBundlePath.replacingOccurrences(of: "'", with: "'\\''")
        return """
        #!/bin/sh
        \(marker)
        APP='\(escaped)'
        if [ ! -d "$APP" ]; then
            APP='rustyfiles'
        fi
        if [ "$#" -eq 0 ]; then
            exec open -a "$APP"
        fi
        for arg in "$@"; do
            case "$arg" in
                -h|--help)
                    printf 'Usage: %s [path ...]\\n' "$(basename "$0")"
                    exit 0
                    ;;
                /*)
                    p="$arg"
                    ;;
                *)
                    p="$PWD/$arg"
                    ;;
            esac
            if [ -d "$p" ]; then
                p=$(cd "$p" 2>/dev/null && pwd -P || printf '%s' "$p")
            elif [ -e "$p" ]; then
                dir=$(dirname "$p")
                base=$(basename "$p")
                dir=$(cd "$dir" 2>/dev/null && pwd -P || printf '%s' "$dir")
                p="$dir/$base"
            fi
            set -- "$@" "$p"
            shift
        done
        exec open -a "$APP" "$@"
        """
    }

    static func isManagedLauncher(at url: URL) -> Bool {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return false }
        return text.contains(marker)
    }

    /// Picks `/usr/local/bin` when writable, otherwise falls back to `~/.local/bin`.
    static func preferredInstallDirectory(
        in directories: [URL] = defaultSearchDirectories,
        fileManager: FileManager = .default
    ) throws -> URL {
        for dir in directories {
            var isDir: ObjCBool = false
            if fileManager.fileExists(atPath: dir.path, isDirectory: &isDir), isDir.boolValue {
                if fileManager.isWritableFile(atPath: dir.path) { return dir }
                continue
            }
            // Only auto-create directories inside the user's home folder.
            let home = fileManager.homeDirectoryForCurrentUser.path
            if dir.path.hasPrefix(home) {
                try fileManager.createDirectory(at: dir, withIntermediateDirectories: true)
                if fileManager.isWritableFile(atPath: dir.path) { return dir }
            }
        }
        throw InstallError.noWritableDirectory
    }

    @discardableResult
    static func install(
        into directory: URL? = nil,
        appBundlePath: String = Bundle.main.bundlePath,
        fileManager: FileManager = .default
    ) throws -> URL {
        let targetDir = try directory ?? preferredInstallDirectory(fileManager: fileManager)
        try fileManager.createDirectory(at: targetDir, withIntermediateDirectories: true)

        // Check for conflicts before writing so we never leave a partial install behind.
        for name in commandNames {
            let dest = targetDir.appendingPathComponent(name)
            if fileManager.fileExists(atPath: dest.path), !isManagedLauncher(at: dest) {
                throw InstallError.existingFileConflict(dest.path)
            }
        }

        let content = scriptContent(appBundlePath: appBundlePath)
        for name in commandNames {
            let dest = targetDir.appendingPathComponent(name)
            try content.write(to: dest, atomically: true, encoding: .utf8)
            try fileManager.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dest.path)
        }
        return targetDir
    }

    static func uninstall(
        from directories: [URL] = defaultSearchDirectories,
        fileManager: FileManager = .default
    ) throws {
        for dir in directories {
            for name in commandNames {
                let dest = dir.appendingPathComponent(name)
                guard fileManager.fileExists(atPath: dest.path), isManagedLauncher(at: dest) else { continue }
                try fileManager.removeItem(at: dest)
            }
        }
    }

    static func installInteractive() {
        do {
            _ = try install()
            NotificationCenter.default.post(name: .rfSettingsChanged, object: nil, userInfo: ["key": "terminalCommand"])
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    static func uninstallInteractive() {
        do {
            try uninstall()
            NotificationCenter.default.post(name: .rfSettingsChanged, object: nil, userInfo: ["key": "terminalCommand"])
        } catch {
            NSAlert(error: error).runModal()
        }
    }
}
