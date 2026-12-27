#![forbid(unsafe_code)]

fn main() -> bevy::app::AppExit {
    let exit = origins::app(std::env::args_os().skip(1)).run();
    bevy::log::info!(?exit, "Game exited");
    exit
}
