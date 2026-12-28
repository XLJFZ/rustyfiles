//! F3D (f3d.app), a free viewer of 3D models, when the user has it installed and turned it on (setting `look_f3d`): it shows a model in
//! DirectLook (`look/viewers/f3d.rs`).
//!
//! WHY A PROGRAM OF ITS OWN. It reads formats that take a whole CAD or scene library, STEP and USD among them. A damaged model can end only
//! that process, never the file manager. Nothing of it comes with us: without it installed the models keep the previews they had.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The types left to F3D: models and nothing else (it reads some pictures and medical scans too), and not those of the built-in preview
/// (PR 3131: obj, stl, ply, fbx, gltf, glb, usda, abc). A usd is most often the binary kind, which that one does not read.
pub const EXTENSIONS: &[&str] = &["step", "stp", "iges", "igs", "brep", "dae", "3ds", "3mf", "off", "usd", "usdc", "usdz", "wrl", "vrml", "drc", "splat", "spz"];

/// Whether a file with this extension (lower case) is a model F3D opens.
pub fn is_model(ext: &str) -> bool {
    EXTENSIONS.contains(&ext)
}

/// The folder F3D's programs are in. The first call looks for it on the disk, so `look_for` makes it on a worker.
fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            let usual = std::env::var_os("ProgramFiles").map(|d| PathBuf::from(d).join(r"F3D\bin"));
            usual
                .filter(|d| d.join("f3d.exe").is_file())
                .or_else(|| rf_win::editors::registered_program("F3D", r"bin\f3d.exe").and_then(|exe| exe.parent().map(Path::to_path_buf)))
        })
        .as_deref()
}

/// Finds F3D ahead of the first model. Blocking.
pub fn look_for() {
    folder();
}

pub fn installed() -> bool {
    folder().is_some()
}

/// The program that opens a window.
pub fn viewer() -> Option<PathBuf> {
    folder().map(|d| d.join("f3d.exe"))
}

#[cfg(test)]
mod tests {
    use super::is_model;

    #[test]
    fn models_are_told_from_what_f3d_also_reads() {
        assert!(is_model("step") && is_model("usdz"));
        assert!(!is_model("glb") && !is_model("obj"), "the built-in preview's own");
        assert!(!is_model("png") && !is_model("dcm"), "a picture and a scan keep their own viewers");
    }
}
