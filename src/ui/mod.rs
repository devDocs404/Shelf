pub mod app;
pub mod card;
pub mod modals;
pub mod theme;

pub fn run(data_dir_override: Option<std::path::PathBuf>) -> gpui::Result<()> {
    app::run(data_dir_override)
}
