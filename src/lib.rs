extern crate self as godzee_music;

pub mod audio;
pub use godzee_covers as covers;
pub mod discord;
pub mod imports;
pub mod library;
pub use godzee_lyrics as lyrics;
pub mod player_ui;
pub mod providers;
pub mod queue;

/// Android entry point for the native activity; starts the same UI as the
/// desktop binary with an empty file list.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn android_main(app: iced_winit::android::AndroidApp) {
    iced_winit::android::set_app(app);
    let player = match audio::Player::new() {
        Ok(player) => player,
        Err(_) => return,
    };
    let _ = player_ui::run(player, std::iter::empty());
}
