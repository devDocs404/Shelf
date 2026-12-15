#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ui;

use std::path::PathBuf;

fn attach_console() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        attach_console();
        println!("shelf {}", shelf::core::self_update::current_version());
        return std::process::ExitCode::SUCCESS;
    }

    if args.iter().any(|a| a == "--help" || a == "-h") {
        attach_console();
        println!("Shelf v{} — Standalone Rust App Launcher", shelf::core::self_update::current_version());
        println!("Usage: shelf.exe [--version] [--cleanup-old] [--data-dir <path>]");
        return std::process::ExitCode::SUCCESS;
    }

    shelf::core::self_update::cleanup_old_binary();

    let data_dir = args
        .windows(2)
        .find(|w| w[0] == "--data-dir")
        .map(|w| PathBuf::from(&w[1]));

    let _single_instance = if data_dir.is_none() {
        match shelf::platform::acquire_single_instance() {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => return std::process::ExitCode::SUCCESS,
            Err(_) => None,
        }
    } else {
        None
    };

    if let Err(err) = ui::run(data_dir) {
        attach_console();
        eprintln!("Could not start Shelf: {err}");
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
