pub mod protocol;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::mods::scripting::{ScriptHost, collect_api_entries};
use crate::play::camera::events::parse_raw_song_event;
use crate::play::characters::{CharacterActor, CharacterRole};
use crate::play::notes::data::{NoteSprite, SongNoteData};
use crate::play::plugin::{PendingSongReload, PendingSongSeek};
use crate::play::scene::PlayState;
use crate::play::stage::StagePropVisual;
use crate::play::stage::paths::parse_hex_color;
use crate::play::types::{PauseMode, PlayPhase};

use protocol::{
    EDITOR_BRIDGE_PROTOCOL_VERSION, EditorEnvelope, EditorEventPatch, EditorNotePatch,
    EditorRequest, EditorResponse, EditorTelemetryEvent,
};

struct IncomingBridgeMsg {
    envelope: EditorEnvelope,
    reply_tx: Sender<String>,
}

/// Localhost TCP JSON-Lines IPC bridge for external standalone editors (e.g. Heaven Composer).
///
/// Only initialized when `--editor-bridge <port>` is passed on the CLI; zero overhead otherwise.
#[derive(Resource)]
pub struct EditorBridgeResource {
    pub port: u16,
    rx: Mutex<Receiver<IncomingBridgeMsg>>,
    telemetry_clients: Arc<Mutex<Vec<Sender<String>>>>,
    stop_flag: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
    telemetry_accum_s: f32,
    last_error_counts: (usize, usize),
    start_paused_applied: bool,
    start_paused: bool,
}

impl Drop for EditorBridgeResource {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl EditorBridgeResource {
    pub fn start(port: u16, start_paused: bool) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("failed to bind editor bridge on 127.0.0.1:{port}: {e}"))?;
        let _ = listener.set_nonblocking(true);

        let (tx, rx) = mpsc::channel::<IncomingBridgeMsg>();
        let telemetry_clients: Arc<Mutex<Vec<Sender<String>>>> =
            Arc::new(Mutex::new(Vec::new()));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let stop_clone = Arc::clone(&stop_flag);
        let clients_clone = Arc::clone(&telemetry_clients);
        let handle = thread::Builder::new()
            .name("oxide-editor-bridge".into())
            .spawn(move || {
                run_accept_loop(listener, tx, clients_clone, stop_clone);
            })
            .map_err(|e| format!("failed to spawn editor bridge thread: {e}"))?;

        info!("[EditorBridge] Listening on 127.0.0.1:{port} (protocol {EDITOR_BRIDGE_PROTOCOL_VERSION})");

        Ok(Self {
            port,
            rx: Mutex::new(rx),
            telemetry_clients,
            stop_flag,
            accept_thread: Some(handle),
            telemetry_accum_s: 0.0,
            last_error_counts: (0, 0),
            start_paused_applied: false,
            start_paused,
        })
    }

    fn broadcast_telemetry(&self, event: &str, data: Value) {
        let Ok(line) = serde_json::to_string(&EditorTelemetryEvent {
            event: event.to_string(),
            data,
        }) else {
            return;
        };
        if let Ok(mut clients) = self.telemetry_clients.lock() {
            clients.retain(|tx| tx.send(line.clone()).is_ok());
        }
    }
}

fn run_accept_loop(
    listener: TcpListener,
    cmd_tx: Sender<IncomingBridgeMsg>,
    telemetry_clients: Arc<Mutex<Vec<Sender<String>>>>,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _addr)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                let Ok(write_stream) = stream.try_clone() else {
                    continue;
                };
                let (out_tx, out_rx) = mpsc::channel::<String>();
                if let Ok(mut clients) = telemetry_clients.lock() {
                    clients.push(out_tx.clone());
                }

                // Writer thread for responses & telemetry lines
                let _ = thread::Builder::new()
                    .name("oxide-editor-writer".into())
                    .spawn(move || {
                        let mut writer = write_stream;
                        while let Ok(line) = out_rx.recv() {
                            if writeln!(writer, "{line}").is_err() || writer.flush().is_err() {
                                break;
                            }
                        }
                    });

                // Reader thread for incoming JSON-Lines requests
                let req_tx = cmd_tx.clone();
                let reply_tx = out_tx;
                let _ = thread::Builder::new()
                    .name("oxide-editor-reader".into())
                    .spawn(move || {
                        let reader = BufReader::new(stream);
                        for line in reader.lines() {
                            let Ok(raw) = line else {
                                break;
                            };
                            let trimmed = raw.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            match serde_json::from_str::<EditorEnvelope>(trimmed) {
                                Ok(envelope) => {
                                    if req_tx
                                        .send(IncomingBridgeMsg {
                                            envelope,
                                            reply_tx: reply_tx.clone(),
                                        })
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                                Err(err) => {
                                    let resp = EditorResponse::err(None, format!("invalid json: {err}"));
                                    if let Ok(s) = serde_json::to_string(&resp) {
                                        let _ = reply_tx.send(s);
                                    }
                                }
                            }
                        }
                    });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(12));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

/// Builds a JSON description of all registered Oxide scripting API bindings for external editor autocomplete.
pub fn build_api_schema_json() -> Value {
    let entries: Vec<Value> = collect_api_entries()
        .into_iter()
        .map(|entry| {
            json!({
                "names": entry.names,
                "arities": entry.arities,
            })
        })
        .collect();
    json!({
        "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION,
        "count": entries.len(),
        "entries": entries,
    })
}

/// Deterministically seeks `PlayState` to `target_ms`, resetting camera and replaying song events
/// chronologically when scrubbing backwards so camera zoom/focus match the target timestamp.
pub fn apply_editor_deterministic_seek(state: &mut PlayState, target_ms: f64) {
    let clamped = target_ms.max(0.0);
    let prev_pos = state.conductor.song_position_ms;
    state.starting_song = false;
    state.is_in_countdown = false;
    state.countdown_paused = false;
    if state.phase == PlayPhase::Countdown {
        state.phase = PlayPhase::Playing;
    }

    if clamped < prev_pos {
        state.reset_camera(true, true, true);
        for ev in &mut state.song_events {
            ev.triggered = false;
        }
    }

    state.conductor.update(clamped);
    state.last_raw_audio_ms = None;
    state.process_song_events();

    // Snap active camera tweens when scrubbing backwards so static frames match target values cleanly.
    if clamped < prev_pos {
        if let Some(tw) = state.camera.zoom_tween.take() {
            state.camera.current_zoom = tw.target;
        }
        if let Some(tw) = state.camera.follow_x_tween.take() {
            state.camera.follow_point[0] = tw.target;
        }
        if let Some(tw) = state.camera.follow_y_tween.take() {
            state.camera.follow_point[1] = tw.target;
        }
    }

    state.player_strumline.seek_to(clamped);
    state.opponent_strumline.seek_to(clamped);
}

/// Replaces `PlayState` song events in memory and immediately rebuilds `ScrollVelocityTimeline`.
pub fn patch_events_in_memory(state: &mut PlayState, patches: &[EditorEventPatch]) -> usize {
    let mut next_events: Vec<_> = patches
        .iter()
        .map(|p| parse_raw_song_event(p.time_ms, p.kind.clone(), p.value.clone()))
        .collect();
    next_events.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    let count = next_events.len();
    state.song_events = next_events;
    state.rebuild_scroll_velocities();
    let cur_ms = state.conductor.song_position_ms;
    apply_editor_deterministic_seek(state, cur_ms);
    count
}

/// Replaces player and/or opponent strumline notes in memory for instant editor preview.
pub fn patch_notes_in_memory(
    state: &mut PlayState,
    player_notes: Option<&[EditorNotePatch]>,
    opponent_notes: Option<&[EditorNotePatch]>,
) -> (usize, usize) {
    let mut next_id: usize = 1;
    let convert = |list: &[EditorNotePatch], id_gen: &mut usize| -> Vec<NoteSprite> {
        let mut out: Vec<NoteSprite> = list
            .iter()
            .filter_map(|p| {
                let id = *id_gen;
                *id_gen += 1;
                NoteSprite::from_data(SongNoteData {
                    id,
                    time_ms: p.time_ms,
                    direction: usize::from(p.lane),
                    sustain_length_ms: p.sustain_length_ms.max(0.0),
                    kind: p.kind.clone(),
                    low_priority: false,
                    scoreable: true,
                })
            })
            .collect();
        out.sort_by(|a, b| a.data.time_ms.total_cmp(&b.data.time_ms));
        out
    };

    let p_count = if let Some(p_list) = player_notes {
        let sprites = convert(p_list, &mut next_id);
        let len = sprites.len();
        state.player_strumline.clean();
        state.player_strumline.notes = sprites;
        state
            .player_strumline
            .seek_to(state.conductor.song_position_ms);
        len
    } else {
        state.player_strumline.notes.len()
    };

    let o_count = if let Some(o_list) = opponent_notes {
        let sprites = convert(o_list, &mut next_id);
        let len = sprites.len();
        state.opponent_strumline.clean();
        state.opponent_strumline.notes = sprites;
        state
            .opponent_strumline
            .seek_to(state.conductor.song_position_ms);
        len
    } else {
        state.opponent_strumline.notes.len()
    };

    (p_count, o_count)
}

fn state_snapshot_json(state: &PlayState) -> Value {
    json!({
        "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION,
        "songId": state.chart.song_id,
        "songName": state.chart.song_name,
        "difficulty": state.current_difficulty,
        "variation": state.current_variation,
        "bpm": state.conductor.bpm(),
        "timeMs": state.conductor.song_position_ms,
        "beat": state.conductor.current_beat,
        "step": state.conductor.current_step,
        "phase": format!("{:?}", state.phase),
        "paused": matches!(state.phase, PlayPhase::Paused(_)),
        "botplay": state.is_bot_play_mode,
        "practice": state.is_practice_mode,
        "playbackRate": state.playback_rate,
        "camera": {
            "x": state.camera.follow_point[0],
            "y": state.camera.follow_point[1],
            "zoom": state.camera.current_zoom,
            "stageZoom": state.camera.stage_zoom,
        },
        "noteCounts": {
            "player": state.player_strumline.notes.len(),
            "opponent": state.opponent_strumline.notes.len(),
        },
        "eventCount": state.song_events.len(),
    })
}

fn diagnostics_json(host: &ScriptHost) -> Value {
    json!({
        "compileErrors": host.compile_errors,
        "runtimeErrors": host.runtime_errors,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn tick_editor_bridge_system(
    time: Res<Time>,
    bridge_opt: Option<ResMut<EditorBridgeResource>>,
    mut state: ResMut<PlayState>,
    mut pending_reload: ResMut<PendingSongReload>,
    mut pending_seek: ResMut<PendingSongSeek>,
    mut script_host: ResMut<ScriptHost>,
    mut props_q: Query<(&mut StagePropVisual, &mut Sprite)>,
    mut actors_q: Query<&mut CharacterActor>,
) {
    let Some(mut bridge) = bridge_opt else {
        return;
    };

    if bridge.start_paused
        && !bridge.start_paused_applied
        && matches!(state.phase, PlayPhase::Countdown | PlayPhase::Playing)
    {
        bridge.start_paused_applied = true;
        state.pause(PauseMode::Charting);
    }

    let mut pending = Vec::new();
    if let Ok(rx) = bridge.rx.lock() {
        while let Ok(msg) = rx.try_recv() {
            pending.push(msg);
        }
    }

    for msg in pending {
        let id = msg.envelope.id;
        let resp = handle_editor_request(
            id,
            msg.envelope.request,
            &mut state,
            &mut pending_reload,
            &mut pending_seek,
            &mut script_host,
            &mut props_q,
            &mut actors_q,
        );
        if let Ok(line) = serde_json::to_string(&resp) {
            let _ = msg.reply_tx.send(line);
        }
    }

    // Push script diagnostics whenever error counts change
    let err_counts = (
        script_host.compile_errors.len(),
        script_host.runtime_errors.len(),
    );
    if err_counts != bridge.last_error_counts {
        bridge.last_error_counts = err_counts;
        bridge.broadcast_telemetry("script_diagnostics", diagnostics_json(&script_host));
    }

    // Push playback telemetry at ~30 Hz
    bridge.telemetry_accum_s += time.delta_secs();
    if bridge.telemetry_accum_s >= (1.0 / 30.0) {
        bridge.telemetry_accum_s = 0.0;
        bridge.broadcast_telemetry("playback_state", state_snapshot_json(&state));
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_editor_request(
    id: Option<u64>,
    req: EditorRequest,
    state: &mut PlayState,
    pending_reload: &mut PendingSongReload,
    pending_seek: &mut PendingSongSeek,
    script_host: &mut ScriptHost,
    props_q: &mut Query<(&mut StagePropVisual, &mut Sprite)>,
    actors_q: &mut Query<&mut CharacterActor>,
) -> EditorResponse {
    match req {
        EditorRequest::Ping => EditorResponse::ok(
            id,
            json!({ "pong": true, "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION }),
        ),
        EditorRequest::GetState => EditorResponse::ok(id, state_snapshot_json(state)),
        EditorRequest::GetApiSchema => EditorResponse::ok(id, build_api_schema_json()),
        EditorRequest::LoadSong {
            song_id,
            difficulty,
            variation,
            paused,
        } => {
            pending_reload.request = Some((song_id, difficulty, variation));
            EditorResponse::ok(id, json!({ "queued": true, "paused": paused }))
        }
        EditorRequest::Seek { time_ms } => {
            apply_editor_deterministic_seek(state, time_ms);
            pending_seek.0 = Some(time_ms.max(0.0));
            EditorResponse::ok(id, json!({ "timeMs": time_ms.max(0.0) }))
        }
        EditorRequest::SetPaused { paused } => {
            if paused {
                state.pause(PauseMode::Charting);
            } else {
                state.resume();
            }
            EditorResponse::ok(id, json!({ "paused": matches!(state.phase, PlayPhase::Paused(_)) }))
        }
        EditorRequest::SetPlaybackRate { rate } => {
            if rate.is_finite() && rate > 0.0 {
                state.playback_rate = rate.clamp(0.1, 10.0);
                EditorResponse::ok(id, json!({ "playbackRate": state.playback_rate }))
            } else {
                EditorResponse::err(id, "playback rate must be positive and finite")
            }
        }
        EditorRequest::SetBotplay { enabled } => {
            state.is_bot_play_mode = enabled;
            EditorResponse::ok(id, json!({ "botplay": state.is_bot_play_mode }))
        }
        EditorRequest::SetPractice { enabled } => {
            state.is_practice_mode = enabled;
            EditorResponse::ok(id, json!({ "practice": state.is_practice_mode }))
        }
        EditorRequest::PatchNotes {
            player_notes,
            opponent_notes,
        } => {
            let (p, o) = patch_notes_in_memory(
                state,
                player_notes.as_deref(),
                opponent_notes.as_deref(),
            );
            EditorResponse::ok(id, json!({ "player": p, "opponent": o }))
        }
        EditorRequest::PatchEvents { events } => {
            let count = patch_events_in_memory(state, &events);
            EditorResponse::ok(id, json!({ "eventCount": count }))
        }
        EditorRequest::PatchStageProp {
            name,
            position,
            scale,
            visible,
            opacity,
            color,
            layer,
        } => {
            let mut updated = 0usize;
            for (mut vis, mut sprite) in props_q.iter_mut() {
                if vis.name == name {
                    if let Some(pos) = position {
                        vis.base_position = pos;
                    }
                    if let Some(sc) = scale {
                        vis.base_scale = sc;
                    }
                    if let Some(v) = visible {
                        vis.visible = v;
                    }
                    if let Some(a) = opacity {
                        sprite.color = sprite.color.with_alpha(a.clamp(0.0, 1.0));
                    }
                    if let Some(ref hex) = color {
                        let a = sprite.color.alpha();
                        sprite.color = parse_hex_color(hex).with_alpha(a);
                    }
                    if let Some(z) = layer {
                        vis.z_layer = z;
                    }
                    updated += 1;
                }
            }
            EditorResponse::ok(id, json!({ "updated": updated }))
        }
        EditorRequest::PatchCharacterSlot {
            role,
            position,
            camera_offset,
            scale,
        } => {
            let target_role = match role.trim().to_ascii_lowercase().as_str() {
                "player" | "bf" | "boyfriend" => Some(CharacterRole::Player),
                "opponent" | "dad" => Some(CharacterRole::Opponent),
                "spectator" | "gf" | "girlfriend" => Some(CharacterRole::Spectator),
                _ => None,
            };
            let Some(target_role) = target_role else {
                return EditorResponse::err(id, format!("unknown character role '{role}'"));
            };
            let mut updated = 0usize;
            for mut actor in actors_q.iter_mut() {
                if actor.mirror_of.is_none() && actor.role == target_role {
                    if let Some(pos) = position {
                        actor.slot.position = pos;
                    }
                    if let Some(cam) = camera_offset {
                        actor.slot.camera_offset = cam;
                    }
                    if let Some(sc) = scale {
                        actor.slot.scale = sc;
                    }
                    updated += 1;
                }
            }
            EditorResponse::ok(id, json!({ "updated": updated }))
        }
        EditorRequest::ReloadScript { id: script_id, source } => {
            let lang = if script_id.ends_with(".lua") {
                "lua"
            } else {
                "rhai"
            };
            let src = crate::mods::scripting::ScriptSource {
                id: script_id.clone(),
                mod_id: "editor".to_string(),
                name: script_id.clone(),
                scope: crate::mods::ScriptScope::Global,
                priority: 100,
                path: None,
                code: source,
            };
            match script_host.load_source(lang, src) {
                Ok(()) => EditorResponse::ok(
                    id,
                    json!({ "reloaded": script_id, "diagnostics": diagnostics_json(script_host) }),
                ),
                Err(err) => EditorResponse::err(id, format!("script compile error: {err}")),
            }
        }
        EditorRequest::StartPlaytest {
            from_ms,
            botplay,
            practice,
        } => {
            state.is_bot_play_mode = botplay;
            state.is_practice_mode = practice;
            if matches!(state.phase, PlayPhase::Paused(_)) {
                state.resume();
            }
            apply_editor_deterministic_seek(state, from_ms);
            pending_seek.0 = Some(from_ms.max(0.0));
            EditorResponse::ok(
                id,
                json!({ "playing": true, "fromMs": from_ms.max(0.0), "botplay": botplay, "practice": practice }),
            )
        }
    }
}
