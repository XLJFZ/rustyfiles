//! Our own standard handles (issue 5824).

/// Lets go of standard handles that lead to NUL, in a process with no console. A program started with `std::process::Command`
/// gets our handles, so from a process that was itself started with NUL ones (the dock and desktop host, and what the desktop
/// starts) a console program's window stayed empty (issue 5824). With no handles it writes to its console. Pipes and files stay.
pub fn drop_null_std_handles() {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{FILE_TYPE_CHAR, GetFileType};
    use windows::Win32::System::Console::{GetConsoleCP, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};

    // SAFETY: plain queries, and setting one of our own standard handles to none.
    unsafe {
        // (with a console, a character handle is that console's own)
        if GetConsoleCP() != 0 {
            return;
        }
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if GetStdHandle(which).is_ok_and(|h| GetFileType(h) == FILE_TYPE_CHAR) {
                let _ = SetStdHandle(which, HANDLE::default());
            }
        }
    }
}
