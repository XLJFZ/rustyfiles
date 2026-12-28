//! Telling an MPEG transport stream from the other `.ts` files (#5961). shared-mime-info names `.ts` for Qt's translation
//! files too and TypeScript uses it as well, so the extension alone cannot say what opens the file or draws its thumbnail.

use std::io::Read;
use std::path::Path;

/// `.ts` or `.mts`: the extensions whose first bytes decide.
pub fn has_shared_extension(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ts") || e.eq_ignore_ascii_case("mts"))
}

/// A `.ts` or `.mts` file that starts like a transport stream. Reads the file's head, so only from a worker.
pub fn is_transport_stream_file(path: &Path) -> bool {
    // (a regular file only: opening a pipe of that name would wait for a writer)
    if !has_shared_extension(path) || !path.is_file() {
        return false;
    }
    let mut head = [0u8; 600];
    let Ok(mut file) = std::fs::File::open(path) else { return false };
    let n = file.read(&mut head).unwrap_or(0);
    is_transport_stream(&head[..n])
}

/// Packets of 188 bytes (or 192, with a 4-byte time stamp in front) that each begin with 0x47.
fn is_transport_stream(head: &[u8]) -> bool {
    let synced = |start: usize, step: usize| (0..3).all(|k| head.get(start + k * step) == Some(&0x47));
    synced(0, 188) || synced(4, 192)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_is_told_from_a_source_file() {
        let dir = std::env::temp_dir().join(format!("rf-mpegts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut stream = vec![0u8; 600];
        let mut stamped = vec![0u8; 600];
        for k in 0..3 {
            stream[k * 188] = 0x47;
            stamped[4 + k * 192] = 0x47;
        }
        for (name, bytes) in [("clip.ts", &stream), ("clip.MTS", &stamped)] {
            std::fs::write(dir.join(name), bytes).unwrap();
            assert!(is_transport_stream_file(&dir.join(name)), "{name}");
        }
        std::fs::write(dir.join("app.ts"), "export const a = 1;\n").unwrap();
        assert!(!is_transport_stream_file(&dir.join("app.ts")));
        std::fs::write(dir.join("clip.bin"), &stream).unwrap();
        assert!(!is_transport_stream_file(&dir.join("clip.bin")), "other extensions are left to their own type");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
