use bevy::prelude::KeyCode;

use crate::scripting::{HookKind, ScriptEvent};
use crate::utils::constants::{
    COMBO_POPUP_THRESHOLD, HEALTH_MISS_BONUS, HIT_WINDOW_MS, KEY_COUNT, LAZER_MEH_WINDOW_MS,
};

use crate::play::hud::judgement::{Judgement, judge_lazer_note, judge_note, score_note};
use crate::play::notes::data::{
    ActiveHold, NoteDirection, NoteSprite, ScrollVelocityTimeline, SongNoteData,
    process_note_window_with,
};
use crate::play::notes::strum::{CharNoteSignal, HoldCoverCmd};
use crate::play::hud::popups::PopupEvent;
use crate::play::scene::PlayState;
use crate::play::types::PreciseInputEvent;

impl PlayState {
    /// Dynamically injects a note into the player or opponent strumline (0..4 player, 4..8 opponent).
    pub fn add_dynamic_note(
        &mut self,
        time_ms: f64,
        dir: usize,
        sustain_length_ms: f64,
        kind: Option<String>,
    ) {
        let is_player = dir < KEY_COUNT;
        let lane_idx = dir % KEY_COUNT;
        let id = self.player_strumline.notes.len() + self.opponent_strumline.notes.len() + 1;
        let kind_scoreable = self.note_kinds.is_scoreable(kind.as_deref());
        let low_priority = self
            .note_kinds
            .get(kind.as_deref())
            .is_some_and(|k| k.low_priority);
        let data = SongNoteData {
            id,
            time_ms,
            direction: lane_idx,
            sustain_length_ms: sustain_length_ms.max(0.0),
            kind,
            low_priority,
            scoreable: is_player && kind_scoreable,
        };
        let Some(sprite) = NoteSprite::from_data(data) else {
            return;
        };
        let spawned_id = sprite.data.id;
        let spawned_dir = sprite.lane.index();
        let spawned_time = sprite.data.time_ms;
        let spawned_len = sprite.data.sustain_length_ms;
        let spawned_kind = sprite.data.kind.clone().unwrap_or_default();
        if is_player {
            if sprite.data.scoreable {
                self.tallies.total_notes += 1;
                let extra = if sprite.is_hold_note() { 2 } else { 1 };
                self.lazer_score.add_total_judgements(extra);
            }
            self.player_strumline.notes.push(sprite);
            self.player_strumline
                .notes
                .sort_by(|a, b| a.data.time_ms.total_cmp(&b.data.time_ms));
            self.player_strumline.active_start_index = 0;
        } else {
            self.opponent_strumline.notes.push(sprite);
            self.opponent_strumline
                .notes
                .sort_by(|a, b| a.data.time_ms.total_cmp(&b.data.time_ms));
            self.opponent_strumline.active_start_index = 0;
        }
        self.pending_hooks.push((
            HookKind::NoteSpawn,
            ScriptEvent::new(HookKind::NoteSpawn)
                .with_field("id", spawned_id as i64)
                .with_field("dir", spawned_dir as i64)
                .with_field("time", spawned_time)
                .with_field("length", spawned_len)
                .with_field("kind", spawned_kind)
                .with_field("is_player", is_player),
        ));
    }
    pub fn generate_song(&mut self) {
        self.song_events = self.chart.events.clone();
        self.song_events
            .sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
        self.rebuild_scroll_velocities();
        self.regen_note_data(self.start_timestamp_ms);
    }

    pub fn rebuild_scroll_velocities(&mut self) {
        self.player_strumline.scroll_velocity =
            ScrollVelocityTimeline::from_events(&self.song_events, "player", &self.conductor)
                .map(std::sync::Arc::new);
        self.opponent_strumline.scroll_velocity =
            ScrollVelocityTimeline::from_events(&self.song_events, "opponent", &self.conductor)
                .map(std::sync::Arc::new);
    }

    pub fn regen_note_data(&mut self, start_time_ms: f64) {
        self.player_strumline.clean();
        self.opponent_strumline.clean();
        self.tallies.total_notes = 0;
        let mut total_lazer_judgements = 0_u32;

        for note in &self.chart.player_notes {
            if note.time_ms >= start_time_ms
                && let Some(mut sprite) = NoteSprite::from_data(note.clone())
            {
                let kind_scoreable = self.note_kinds.is_scoreable(sprite.data.kind.as_deref());
                sprite.data.scoreable = sprite.data.scoreable && kind_scoreable;
                if let Some(k) = self.note_kinds.get(sprite.data.kind.as_deref()) {
                    sprite.data.low_priority = sprite.data.low_priority || k.low_priority;
                }
                if sprite.data.scoreable {
                    self.tallies.total_notes += 1;
                    total_lazer_judgements += if sprite.is_hold_note() { 2 } else { 1 };
                }
                self.player_strumline.notes.push(sprite);
            }
        }
        self.lazer_score.reset(total_lazer_judgements);
        for note in &self.chart.opponent_notes {
            if note.time_ms >= start_time_ms
                && let Some(sprite) = NoteSprite::from_data(note.clone())
            {
                self.opponent_strumline.notes.push(sprite);
            }
        }

        self.player_strumline
            .notes
            .sort_by(|a, b| a.data.time_ms.total_cmp(&b.data.time_ms));
        self.opponent_strumline
            .notes
            .sort_by(|a, b| a.data.time_ms.total_cmp(&b.data.time_ms));
    }

    pub fn handle_skipped_notes(&mut self) {
        let pos_ms = self.conductor.song_position_ms;
        let player_window = if self.lazer_scoring {
            LAZER_MEH_WINDOW_MS
        } else {
            HIT_WINDOW_MS
        };
        self.player_strumline
            .handle_skipped_notes_with(pos_ms, player_window);
        self.opponent_strumline.handle_skipped_notes(pos_ms);
    }

    pub fn on_key_press_precise(
        &mut self,
        direction: NoteDirection,
        key_code: Option<KeyCode>,
        song_position_ms: f64,
        latency_ms: f64,
    ) {
        self.input_press_queue.push_back(PreciseInputEvent {
            direction,
            key_code,
            song_position_ms,
            latency_ms,
        });
    }

    pub fn on_key_release_precise(
        &mut self,
        direction: NoteDirection,
        key_code: Option<KeyCode>,
        song_position_ms: f64,
        latency_ms: f64,
    ) {
        self.input_release_queue.push_back(PreciseInputEvent {
            direction,
            key_code,
            song_position_ms,
            latency_ms,
        });
    }

    pub fn process_input_queue(&mut self) {
        if self.input_press_queue.is_empty() && self.input_release_queue.is_empty() {
            return;
        }
        if self.is_in_cutscene || self.disable_keys || self.is_bot_play_mode {
            self.input_press_queue.clear();
            self.input_release_queue.clear();
            return;
        }

        let has_any_may_hit = self.player_strumline.has_notes_may_hit();
        let start = self.player_strumline.active_start_index;
        let end = self
            .player_strumline
            .next_note_index
            .min(self.player_strumline.notes.len());

        while let Some(input) = self.input_press_queue.pop_front() {
            self.pending_hooks.push((
                HookKind::KeyPress,
                ScriptEvent::new(HookKind::KeyPress)
                    .with_field("dir", input.direction.index() as i64)
                    .with_field("time", input.song_position_ms)
                    .with_field("latency", input.latency_ms),
            ));
            self.player_strumline.press_key(input.direction, input.key_code);
            if self.is_bot_play_mode {
                continue;
            }

            let target_idx = self.player_strumline.notes[start..end]
                .iter()
                .enumerate()
                .filter(|(_, n)| {
                    !n.killed
                        && !n.has_been_hit
                        && !n.has_missed
                        && n.may_hit
                        && n.lane == input.direction
                })
                .min_by_key(|(rel_idx, n)| (n.data.low_priority, *rel_idx))
                .map(|(rel_idx, _)| start + rel_idx);

            match target_idx {
                Some(idx) => {
                    self.good_note_hit(idx, input);
                }
                None => {
                    if self.lazer_scoring
                        && let Some(ref mut hold) =
                            self.player_strumline.active_holds[input.direction.index()]
                    {
                        let hold_note_idx = hold.note_idx;
                        hold.dropped = false;
                        if let Some(note) = self.player_strumline.notes.get_mut(hold_note_idx) {
                            note.hold_dropped = false;
                        }
                        self.player_strumline.hold_confirm(input.direction);
                        self.player_strumline
                            .pending_hold_covers
                            .push(HoldCoverCmd::Start(input.direction));
                    } else {
                        if !self.player_strumline.may_ghost_tap() {
                            self.ghost_note_miss(input.direction, has_any_may_hit);
                            self.player_strumline.pending_char_events.push(CharNoteSignal::GhostMiss {
                                direction: input.direction,
                            });
                        }
                        self.player_strumline.play_press(input.direction);
                    }
                }
            }
        }

        while let Some(input) = self.input_release_queue.pop_front() {
            self.pending_hooks.push((
                HookKind::KeyRelease,
                ScriptEvent::new(HookKind::KeyRelease)
                    .with_field("dir", input.direction.index() as i64)
                    .with_field("time", input.song_position_ms)
                    .with_field("latency", input.latency_ms),
            ));
            self.player_strumline.release_key(input.direction, input.key_code);
            if !self.player_strumline.is_key_held(input.direction) {
                self.player_strumline.play_static(input.direction);
                if self.lazer_scoring {
                    self.try_judge_lazer_tail_release(input);
                }
            }
        }
    }

    pub fn process_notes(&mut self, elapsed_s: f64) {
        let pos_ms = self.conductor.song_position_ms;
        self.process_opponent_notes(pos_ms);

        let start = self.player_strumline.active_start_index;
        let end = self
            .player_strumline
            .next_note_index
            .min(self.player_strumline.notes.len());
        let is_controlled = !self.is_bot_play_mode;
        let hit_window = if self.lazer_scoring {
            LAZER_MEH_WINDOW_MS
        } else {
            HIT_WINDOW_MS
        };

        for idx in start..end {
            let res = {
                let note = &mut self.player_strumline.notes[idx];
                process_note_window_with(note, pos_ms, is_controlled, hit_window)
            };

            if res.botplay_hit {
                let (is_hold, lane, note_id, strum_time_ms, full_length_ms, end_ms, rem, scoreable, note_kind) = {
                    let note = &self.player_strumline.notes[idx];
                    let strum_time_ms = note.data.time_ms;
                    let full_length_ms = note.data.sustain_length_ms;
                    let end_ms = strum_time_ms + full_length_ms;
                    let rem = (end_ms - pos_ms).clamp(0.0, full_length_ms);
                    (
                        note.is_hold_note(),
                        note.lane,
                        note.data.id,
                        strum_time_ms,
                        full_length_ms,
                        end_ms,
                        rem,
                        note.data.scoreable,
                        note.data.kind.clone(),
                    )
                };
                let prev_combo = self.tallies.combo;
                let prev_max_combo = self.tallies.max_combo;
                self.player_strumline.hit_note(idx, true);
                self.pending_hooks.push((
                    HookKind::NoteHit,
                    ScriptEvent::new(HookKind::NoteHit)
                        .with_field("id", note_id as i64)
                        .with_field("note_idx", idx as i64)
                        .with_field("dir", lane.index() as i64)
                        .with_field("time", strum_time_ms)
                        .with_field("length", full_length_ms)
                        .with_field("kind", note_kind.clone().unwrap_or_default())
                        .with_field("judgement", Judgement::Sick.as_str())
                        .with_field("score", 0.0_f64)
                        .with_field("health_change", 0.0_f64)
                        .with_field("combo", self.tallies.combo as i64)
                        .with_field("combo_before", prev_combo as i64)
                        .with_field("max_combo_before", prev_max_combo as i64)
                        .with_field("is_hold", is_hold)
                        .with_field("is_player", true)
                        .with_field("scoreable", scoreable)
                        .with_field("does_notesplash", false)
                        .with_field("play_anim", true),
                ));
                self.player_strumline.pending_char_events.push(CharNoteSignal::Hit {
                    direction: lane,
                    note_kind,
                    good_judgement: Some(true),
                    combo: self.tallies.combo,
                });
                if is_hold {
                    self.player_strumline.active_holds[lane.index()] = Some(ActiveHold {
                        note_idx: idx,
                        note_id,
                        lane,
                        strum_time_ms,
                        full_length_ms,
                        end_ms,
                        remaining_ms: rem,
                        dropped: false,
                        handled_miss: false,
                        scoreable,
                        hit_base: true,
                        body_judged: false,
                        body_broken: false,
                    });
                }
                continue;
            }

            if !res.cont {
                continue;
            }

            let should_miss = {
                let note = &mut self.player_strumline.notes[idx];
                if note.has_missed && !note.handled_miss {
                    note.handled_miss = true;
                    !self.is_bot_play_mode && note.data.scoreable
                } else {
                    false
                }
            };
            if should_miss {
                let (miss_id, miss_dir, miss_time, sustain_len, miss_kind) = {
                    let note = &self.player_strumline.notes[idx];
                    (
                        note.data.id,
                        note.lane,
                        note.data.time_ms,
                        note.data.sustain_length_ms,
                        note.data.kind.clone(),
                    )
                };
                let prev_combo = self.tallies.combo;
                let prev_max_combo = self.tallies.max_combo;
                let prev_health = self.health;
                let prev_score = self.song_score;
                if self.lazer_scoring {
                    self.apply_lazer_miss(HEALTH_MISS_BONUS);
                    if sustain_len > 0.0 && self.player_strumline.active_holds[miss_dir.index()].is_none() {
                        let end_ms = miss_time + sustain_len;
                        let rem = (end_ms - pos_ms).clamp(0.0, sustain_len);
                        let held_now = self.player_strumline.is_key_held(miss_dir);
                        self.player_strumline.notes[idx].hold_remaining_ms = rem;
                        self.player_strumline.notes[idx].hold_dropped = !held_now;
                        self.player_strumline.active_holds[miss_dir.index()] = Some(ActiveHold {
                            note_idx: idx,
                            note_id: miss_id,
                            lane: miss_dir,
                            strum_time_ms: miss_time,
                            full_length_ms: sustain_len,
                            end_ms,
                            remaining_ms: rem,
                            dropped: !held_now,
                            handled_miss: false,
                            scoreable: true,
                            hit_base: false,
                            body_judged: false,
                            body_broken: false,
                        });
                    }
                } else {
                    self.on_note_miss(HEALTH_MISS_BONUS);
                    if sustain_len > 0.0 {
                        self.apply_missed_hold_head_penalty(sustain_len);
                    }
                }
                let health_delta = self.health - prev_health;
                let score_delta = self.song_score - prev_score;
                self.pending_hooks.push((
                    HookKind::NoteMiss,
                    ScriptEvent::new(HookKind::NoteMiss)
                        .with_field("id", miss_id as i64)
                        .with_field("dir", miss_dir.index() as i64)
                        .with_field("time", miss_time)
                        .with_field("length", sustain_len)
                        .with_field("kind", miss_kind.unwrap_or_default())
                        .with_field("health_change", health_delta)
                        .with_field("score_change", score_delta)
                        .with_field("combo_before", prev_combo as i64)
                        .with_field("max_combo_before", prev_max_combo as i64)
                        .with_field("play_sound", true)
                        .with_field("play_anim", true),
                ));
                self.player_strumline.pending_char_events.push(CharNoteSignal::Miss {
                    direction: miss_dir,
                    combo_before: prev_combo,
                });
            }
        }

        self.process_player_holds(elapsed_s, pos_ms);
    }

    pub fn good_note_hit(&mut self, note_idx: usize, input: PreciseInputEvent) {
        let note = &self.player_strumline.notes[note_idx];
        let raw_diff = input.song_position_ms - note.data.time_ms - input.latency_ms;
        let note_diff = if self.lazer_scoring {
            raw_diff
        } else {
            raw_diff.trunc()
        };
        let lazer_judgement = if self.lazer_scoring {
            Some(judge_lazer_note(note_diff))
        } else {
            None
        };
        let judgement = match lazer_judgement {
            Some(lj) => lj.to_popup_judgement(),
            None => judge_note(note_diff),
        };
        let vslice_score = if self.lazer_scoring {
            0.0
        } else {
            f64::from(score_note(note_diff))
        };

        let is_hold = note.is_hold_note();
        let strum_time_ms = note.data.time_ms;
        let full_length_ms = note.data.sustain_length_ms;
        let hold_end_ms = strum_time_ms + full_length_ms;
        let lane = note.lane;
        let note_id = note.data.id;
        let scoreable = note.data.scoreable;
        let note_kind = note.data.kind.clone();
        let rem = (hold_end_ms - self.conductor.song_position_ms).clamp(0.0, full_length_ms);
        let is_combo_break = lazer_judgement
            .map(|lj| lj.is_combo_break())
            .unwrap_or_else(|| judgement.is_combo_break());
        let prev_combo = self.tallies.combo;
        let prev_max_combo = self.tallies.max_combo;
        let prev_health = self.health;
        let does_notesplash = if let Some(lj) = lazer_judgement {
            lj.spawns_splash() && self.player_strumline.show_notesplash
        } else {
            matches!(judgement, Judgement::Sick) && self.player_strumline.show_notesplash
        };

        if self.lazer_scoring
            && is_hold
            && let Some(prev_hold) = self.player_strumline.active_holds[lane.index()].take()
            && prev_hold.note_idx != note_idx
        {
            if let Some(prev_note) = self.player_strumline.notes.get_mut(prev_hold.note_idx) {
                prev_note.hold_remaining_ms = 0.0;
                prev_note.hold_killed = true;
            }
            if prev_hold.scoreable {
                self.apply_lazer_tail_result(
                    &prev_hold,
                    crate::play::hud::judgement::LazerJudgement::Miss,
                    self.conductor.song_position_ms - prev_hold.end_ms,
                );
            }
        }

        self.player_strumline.hit_note(note_idx, !is_combo_break);
        if does_notesplash {
            self.player_strumline.pending_splashes.push(lane);
        }

        if is_hold {
            self.player_strumline.active_holds[lane.index()] = Some(ActiveHold {
                note_idx,
                note_id,
                lane,
                strum_time_ms,
                full_length_ms,
                end_ms: hold_end_ms,
                remaining_ms: rem,
                dropped: false,
                handled_miss: false,
                scoreable,
                hit_base: true,
                body_judged: false,
                body_broken: false,
            });
        }

        self.player_vocals_volume = 1.0;
        let mut applied_score = vslice_score;
        if scoreable {
            self.tallies.total_notes_hit += 1;
            if let Some(lj) = lazer_judgement {
                applied_score = self.record_lazer_tally(lj, lj.health_change());
            } else {
                self.apply_score(vslice_score, judgement, judgement.health_change(), is_combo_break);
            }
            if !matches!(judgement, Judgement::Miss) && self.popups_visible {
                let combo = (self.tallies.combo >= COMBO_POPUP_THRESHOLD).then_some(self.tallies.combo);
                self.pending_popups.push(PopupEvent { judgement: Some(judgement), combo });
            }
        }
        let health_delta = self.health - prev_health;
        self.player_strumline.pending_char_events.push(CharNoteSignal::Hit {
            direction: lane,
            note_kind: note_kind.clone(),
            good_judgement: scoreable.then_some(!is_combo_break),
            combo: if is_combo_break { prev_combo } else { self.tallies.combo },
        });
        let mut hook_event = ScriptEvent::new(HookKind::NoteHit)
            .with_field("id", note_id as i64)
            .with_field("note_idx", note_idx as i64)
            .with_field("dir", lane.index() as i64)
            .with_field("time", strum_time_ms)
            .with_field("length", full_length_ms)
            .with_field("kind", note_kind.unwrap_or_default())
            .with_field("judgement", judgement.as_str())
            .with_field("score", if scoreable { applied_score } else { 0.0 })
            .with_field("health_change", health_delta)
            .with_field("combo", self.tallies.combo as i64)
            .with_field("combo_before", prev_combo as i64)
            .with_field("max_combo_before", prev_max_combo as i64)
            .with_field("is_hold", is_hold)
            .with_field("is_player", true)
            .with_field("diff_ms", note_diff)
            .with_field("scoreable", scoreable)
            .with_field("does_notesplash", does_notesplash)
            .with_field("play_anim", true);
        if let Some(lj) = lazer_judgement {
            hook_event = hook_event.with_field("lazer_judgement", lj.as_str());
        }
        self.pending_hooks.push((HookKind::NoteHit, hook_event));
    }
}
