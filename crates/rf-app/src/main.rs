#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    if rf_win::thumbs::jpeg_xl_worker() {
        return;
    }
    rf_app::main();
    rf_app::end_after_pdf(0);
}
