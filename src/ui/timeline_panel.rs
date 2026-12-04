use std::time::{Duration, Instant};

use crate::canvas::{SharedStudioState, ToolController};

use super::font::{measure_text, GLYPH_H};
use super::pixui::{PixUi, Rect};
use super::skin::{IconKind, COL_ACCENT_GOLD, COL_TEXT};
use super::PlaybackState;

pub fn advance_playback(
    shared_state: &SharedStudioState,
    playback: &mut PlaybackState,
) -> Option<Duration> {
    if !playback.playing {
        return None;
    }

    let now = Instant::now();
    let dt = playback
        .last_tick
        .map(|prev| now.saturating_duration_since(prev).as_secs_f64())
        .unwrap_or(0.0);
    playback.last_tick = Some(now);

    let (fps, frame_count) = {
        let guard = shared_state.lock().expect("studio state lock");
        (guard.doc.fps.clamp(1, 24), guard.doc.frames.len())
    };

    if frame_count == 0 {
        return None;
    }

    let frame_period = 1.0 / (fps as f64);
    playback.accumulator_secs += dt.min(0.5);

    if playback.accumulator_secs >= frame_period {
        playback.accumulator_secs %= frame_period;
        if frame_count > 1 {
            let mut guard = shared_state.lock().expect("studio state lock");
            let len = guard.doc.frames.len();
            if len > 0 {
                guard.doc.active_frame = (guard.doc.active_frame + 1) % len;
            }
        }
    }

    let remaining = (frame_period - playback.accumulator_secs).max(0.005);
    Some(Duration::from_secs_f64(remaining))
}

pub fn show_timeline_panel(
    ui: &mut PixUi<'_>,
    rect: Rect,
    shared_state: &SharedStudioState,
    tool_ctrl: &mut ToolController,
    playback: &mut PlaybackState,
    scroll_x: &mut i32,
) {
    ui.panel(rect);

    let (frame_count, active_frame, mut fps) = {
        let guard = shared_state.lock().expect("studio state lock");
        (
            guard.doc.frames.len(),
            guard.doc.active_frame,
            guard.doc.fps.clamp(1, 24),
        )
    };

    let y = rect.y + 4;
    let h = rect.h - 8;
    let ty = rect.y + (rect.h - GLYPH_H) / 2;
    let mut x = rect.x + 6;

    ui.buf.draw_text_shadow(x, ty, "TIMELINE", COL_ACCENT_GOLD);
    x += measure_text("TIMELINE") + 6;
    ui.separator_v(x, y + 1, h - 2);
    x += 5;

    let play_icon = if playback.playing {
        IconKind::Pause
    } else {
        IconKind::Play
    };
    if ui.button(
        Rect::new(x, y, 18, h),
        "",
        Some(play_icon),
        playback.playing,
        true,
        Some("Play / Pause (Space)"),
    ) {
        playback.toggle();
    }
    x += 22;

    let fps_label = format!("{}fps", fps);
    ui.buf.draw_text(x, ty, &fps_label, COL_TEXT);
    x += 34;

    if ui.slider_u32("timeline_fps", Rect::new(x, y + 1, 56, h - 2), &mut fps, 1, 24) {
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.doc.set_fps(fps);
    }
    x += 60;

    ui.separator_v(x, y + 1, h - 2);
    x += 5;

    if ui.button(
        Rect::new(x, y, 22, h),
        "F",
        Some(IconKind::Plus),
        false,
        true,
        Some("Add Frame"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.apply_add_frame();
    }
    x += 24;

    if ui.button(
        Rect::new(x, y, 26, h),
        "Dup",
        None,
        false,
        true,
        Some("Duplicate Active Frame"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        guard.apply_duplicate_frame();
    }
    x += 28;

    if ui.button(
        Rect::new(x, y, 18, h),
        "",
        Some(IconKind::Trash),
        false,
        frame_count > 1,
        Some("Delete Active Frame"),
    ) {
        tool_ctrl.abort_stroke();
        let mut guard = shared_state.lock().expect("studio state lock");
        let _ = guard.apply_delete_frame();
    }
    x += 22;

    ui.separator_v(x, y + 1, h - 2);
    x += 5;

    // Scrollable frame tabs
    let strip_w = (rect.right() - x - 5).max(20);
    let strip = Rect::new(x, y, strip_w, h);
    ui.sunken(strip);

    let inner = strip.inset(2);
    let tab_w = 24;
    let gap = 2;
    let content_w = (frame_count as i32) * (tab_w + gap);
    let max_scroll = (content_w - inner.w).max(0);
    if ui.hovered(strip) && ui.input.scroll_y.abs() > 0.0 {
        *scroll_x = (*scroll_x - (ui.input.scroll_y * 16.0) as i32).clamp(0, max_scroll);
    }
    *scroll_x = (*scroll_x).clamp(0, max_scroll);

    let prev_clip = ui.buf.clip_rect();
    ui.buf.set_clip(inner.intersect(prev_clip));

    for idx in 0..frame_count {
        let fx = inner.x + (idx as i32) * (tab_w + gap) - *scroll_x;
        let fr = Rect::new(fx, inner.y, tab_w, inner.h);
        if fr.right() < inner.x || fr.x > inner.right() {
            continue;
        }
        let label = format!("F{}", idx + 1);
        if ui.button(fr, &label, None, idx == active_frame, true, None) {
            tool_ctrl.abort_stroke();
            let mut guard = shared_state.lock().expect("studio state lock");
            let _ = guard.apply_select_frame(idx);
        }
    }

    ui.buf.set_clip(prev_clip);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use crate::canvas::StudioState;

    use super::*;

    #[test]
    fn playback_wraps_active_frame_cleanly() {
        let state = StudioState::new_shared();
        {
            let mut guard = state.lock().unwrap();
            guard.apply_add_frame();
            guard.doc.set_fps(10);
            guard.doc.active_frame = 1;
        }
        let mut playback = PlaybackState {
            playing: true,
            last_tick: Some(Instant::now() - Duration::from_millis(120)),
            accumulator_secs: 0.0,
        };
        let next = advance_playback(&state, &mut playback);
        assert!(next.is_some());
        assert_eq!(state.lock().unwrap().doc.active_frame, 0);
    }
}
