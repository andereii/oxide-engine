mod cli;
mod core;
mod crash_handler;
mod mods;
mod play;
mod ui;
mod utils;

#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod unit_tests;

pub use crate::core::audio;
pub use crate::core::input;
pub use crate::core::render;
pub use crate::core::render::animations;
pub use crate::mods::scripting;

use cli::LaunchFlags;
use core::preferences::{UserPreferences, VSyncMode};
use core::render::animations::AnimationsPlugin;
use oxin_app::{WindowConfig, run_window};
use play::PlayPlugin;
use ui::{
    ActiveScene, AppScene, LoadingScreenPlugin, MainMenuPlugin, MenuGameplayOptions,
    MenuSharedPlugin, QuickPanelPlugin, SoundTrayPlugin, TitlePlugin,
};
use utils::alphabet::AlphabetPlugin;

fn main() {
    ui::menu_shared::configure_process_allocator();
    crash_handler::install();

    let flags = LaunchFlags::from_env_args();
    if flags.show_help {
        LaunchFlags::print_help();
        return;
    }
    if flags.test_crash {
        crash_handler::trigger_test_crash();
    }

    let preferences = UserPreferences::load_default();
    // CLI flags apply as session-only overrides so they never overwrite saved user preferences.
    if let Some(ds) = flags.downscroll {
        let _ = preferences.set_override("downscroll", serde_json::json!(ds));
    }
    if flags.no_shaders {
        let _ = preferences.set_override("noShaders", serde_json::json!(true));
    }
    if let Some(vs) = flags.vsync {
        let _ = preferences.set_override(
            "vsyncMode",
            serde_json::json!(if vs { "On" } else { "Off" }),
        );
    } else if let Ok(env_vsync) = std::env::var("OXIDE_VSYNC") {
        let _ = preferences.set_override(
            "vsyncMode",
            serde_json::json!(if env_vsync != "0" { "On" } else { "Off" }),
        );
    }

    let pref_snap = preferences.snapshot();
    let started_from_cli = flags.has_play_flags();
    let app_scene = AppScene {
        current: if started_from_cli {
            ActiveScene::Play
        } else {
            ActiveScene::Title
        },
        started_from_cli,
        pending_launch: None,
        exit_to_menu_requested: false,
        play_hud_spawned: false,
        options: MenuGameplayOptions {
            downscroll: pref_snap.downscroll,
            ghost_tap: pref_snap.ghost_tap,
            lazer_scoring: pref_snap.lazer_scoring,
            score_hud_mode: pref_snap.parsed_score_hud_mode(),
            global_offset: pref_snap.global_offset,
            zoom_camera: pref_snap.zoom_camera,
            botplay: flags.bot_play_mode,
            practice_mode: flags.practice_mode,
            no_shaders: pref_snap.no_shaders,
            subtitle_template: pref_snap.parsed_subtitle_template(),
            subtitle_highlight: pref_snap.parsed_subtitle_highlight(),
            subtitle_idle_preset: pref_snap.subtitle_idle_preset,
        },
    };

    let vsync = pref_snap.vsync_mode != VSyncMode::Off;
    let present_mode = Some(pref_snap.vsync_mode.to_present_mode());
    let fullscreen = pref_snap.auto_fullscreen;
    let debug_display_cfg = pref_snap.debug_display_config();
    let render_backend = flags.render_backend;
    let play_prefs = preferences.clone();
    run_window(
        WindowConfig {
            title: if started_from_cli {
                "Oxide Engine - PlayState".to_string()
            } else {
                "Oxide Engine - Friday Night Funkin'".to_string()
            },
            vsync,
            present_mode,
            fullscreen,
            render_backend,
            ..Default::default()
        },
        move |app| {
            app.insert_resource(preferences)
                .insert_resource(debug_display_cfg)
                .insert_resource(app_scene)
                .add_plugins((
                    AnimationsPlugin,
                    AlphabetPlugin,
                    LoadingScreenPlugin,
                    SoundTrayPlugin,
                    MenuSharedPlugin,
                    QuickPanelPlugin,
                    TitlePlugin,
                    MainMenuPlugin,
                    PlayPlugin::with_flags_and_preferences(flags, play_prefs),
                ));
        },
    );
}
