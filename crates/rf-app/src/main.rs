#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    rf_app::main();
    rf_app::end_after_pdf(0);
}
