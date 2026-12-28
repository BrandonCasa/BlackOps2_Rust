#![forbid(unsafe_code)]

fn main() -> bevy::app::AppExit {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(feature = "renzora")]
    let exit = origins::app(arguments.into_iter()).run();
    #[cfg(not(feature = "renzora"))]
    let exit = origins::multiplayer::run(arguments).unwrap_or_else(|message| {
        eprintln!("{message}");
        bevy::app::AppExit::error()
    });
    bevy::log::info!(?exit, "Game exited");
    exit
}
