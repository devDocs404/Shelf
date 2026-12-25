pub mod app;
mod app_page;
pub mod card;
mod command_menu;
pub mod home;
mod jobs;
mod markdown;
pub mod modals;
pub mod motion;
pub mod theme;

pub fn run(data_dir_override: Option<std::path::PathBuf>) -> gpui::Result<()> {
    app::run(data_dir_override)
}
