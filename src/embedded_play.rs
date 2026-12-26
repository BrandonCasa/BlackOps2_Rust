//! Match the Windows runtime's `--embed-parent <hwnd>` launch contract.
use std::ffi::OsStr;

pub(crate) fn active() -> bool {
    has_parent(std::env::args_os().skip(1))
}

fn has_parent(mut args: impl Iterator<Item = impl AsRef<OsStr>>) -> bool {
    args.any(|arg| arg.as_ref() == "--embed-parent")
        && args.next().is_some_and(|value| {
            value
                .as_ref()
                .to_str()
                .is_some_and(|s| s.parse::<isize>().is_ok())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_game_and_current_scene_share_the_same_host() {
        for scene in ["scenes/boot.bsn", "scenes/origins.bsn"] {
            assert!(has_parent(
                [
                    "--no-editor",
                    "--scene",
                    scene,
                    "--embed-parent",
                    "128781920",
                    "--live-link",
                    "2348"
                ]
                .into_iter()
            ));
        }
    }

    #[test]
    fn standalone_and_missing_handles_keep_the_normal_renderer() {
        assert!(!has_parent(
            ["--no-editor", "--scene", "scenes/origins.bsn"].into_iter()
        ));
        assert!(!has_parent(["--embed-parent"].into_iter()));
        assert!(!has_parent(["--embed-parent", "--scene"].into_iter()));
    }
}
