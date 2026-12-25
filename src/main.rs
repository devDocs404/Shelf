#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ui;

use std::time::Duration;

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
        println!(
            "Shelf v{} — Standalone Rust App Launcher",
            shelf::core::self_update::current_version()
        );
        let bin_name = if cfg!(windows) { "shelf.exe" } else { "shelf" };
        println!(
            "Usage: {bin_name} [--version] [--cleanup-old] [--wait-pid <pid>] [--data-dir <path>]"
        );
        return std::process::ExitCode::SUCCESS;
    }

    let cli = shelf::core::self_update::parse_cli_args(&args);
    if let Some(pid) = cli.wait_pid {
        shelf::platform::wait_for_process_exit(pid, Duration::from_secs(15));
    }

    if cli.cleanup_old {
        shelf::core::self_update::cleanup_old_binary_with_retry();
    } else {
        shelf::core::self_update::cleanup_old_binary();
    }

    let _single_instance = if cli.data_dir.is_none() {
        match shelf::platform::acquire_single_instance() {
            Ok(Some(guard)) => Some(guard),
            Ok(None) => return std::process::ExitCode::SUCCESS,
            Err(_) => None,
        }
    } else {
        None
    };

    if let Err(err) = ui::run(cli.data_dir) {
        attach_console();
        eprintln!("Could not start Shelf: {err}");
        return std::process::ExitCode::FAILURE;
    }

    std::process::ExitCode::SUCCESS
}
