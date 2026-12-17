// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let [_, flag, db] = args.as_slice() {
        if flag == "--mcp" {
            if let Err(e) = app_lib::mcp::serve(db.as_ref()) {
                eprintln!("{e:#}");
                std::process::exit(1);
            }
            return;
        }
    }
    app_lib::run()
}
