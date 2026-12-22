#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    let player = godzee_music::audio::Player::new()?;
    let paths = std::env::args_os().skip(1).map(std::path::PathBuf::from);
    godzee_music::player_ui::run(player, paths)?;
    Ok(())
}
