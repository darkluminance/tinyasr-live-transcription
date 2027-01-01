#![windows_subsystem = "windows"]

mod audio;
mod dialog;
mod hotwords;
mod settings;
use settings::{Input, Panel};

use audio::{Event, Session};
use gpui::{
    App, Application, Bounds, ClipboardItem, Context, Div, FocusHandle, FontWeight, KeyDownEvent,
    Timer, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use std::time::{Duration, Instant};

const TEAL: u32 = 0x00b894;
const INK: u32 = 0x142c28;
const MUTED: u32 = 0x536663;

#[derive(Default)]
struct Recorder {
    session: Option<Session>,
    started: Option<Instant>,
    stopping: bool,
    elapsed: Duration,
    level: f32,
    error: Option<String>,
    history: String,
    draft: String,
    caption: String,
    finished: Option<Instant>,
    copied: Option<Instant>,
}

const HOLD_SECONDS: f32 = 1.8;
const FADE_SECONDS: f32 = 0.55;

// Same boundary as showCaption() in web/app.js.
fn current_sentence(text: &str) -> &str {
    for (offset, _) in text.rmatch_indices(['.', '!', '?']) {
        let tail = &text[offset + 1..];
        if tail.starts_with(char::is_whitespace)
            && tail
                .trim_start()
                .starts_with(|ch: char| ch.is_ascii_uppercase())
        {
            return tail.trim_start();
        }
    }
    text
}

impl Recorder {
    fn receive_caption(&mut self, text: String, complete: bool) {
        self.caption = current_sentence(&text).to_owned();
        self.finished = complete.then(Instant::now);
        if complete {
            if !self.history.is_empty() && !text.is_empty() {
                self.history.push(' ');
            }
            self.history.push_str(&text);
            self.draft.clear();
        } else {
            self.draft = text;
        }
    }

    fn freeze_timer(&mut self) {
        if let Some(start) = self.started.take() {
            self.elapsed += start.elapsed();
        }
    }

    fn poll(&mut self) {
        self.level *= 0.84;
        while let Some(session) = &self.session {
            let event = match session.events.try_recv() {
                Ok(event) => event,
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.error
                        .get_or_insert_with(|| "Audio stopped unexpectedly. Try again.".into());
                    Event::Stopped
                }
            };
            match event {
                Event::Ready => {
                    if !self.stopping {
                        self.started = Some(Instant::now());
                    }
                }
                Event::Level(value) => self.level = self.level.max(value),
                Event::Caption(text, final_result) => {
                    self.receive_caption(text, final_result);
                }
                Event::Error(message) => self.error = Some(message),
                Event::Stopped => {
                    self.freeze_timer();
                    self.session = None;
                    self.stopping = false;
                    self.finished = Some(self.finished.unwrap_or_else(Instant::now));
                }
            }
        }
        if self
            .finished
            .is_some_and(|t| t.elapsed().as_secs_f32() >= HOLD_SECONDS + FADE_SECONDS)
        {
            self.caption.clear();
            self.finished = None;
        }
        if self
            .copied
            .is_some_and(|t| t.elapsed().as_secs_f32() >= 1.5)
        {
            self.copied = None;
        }
    }

    fn status(&self) -> &str {
        if let Some(error) = &self.error {
            error
        } else if self.stopping {
            "Finishing transcript…"
        } else if self.started.is_some() {
            "Listening…"
        } else if self.session.is_some() {
            "Starting microphone…"
        } else if !self.history.is_empty() {
            "Click the mic to continue"
        } else if !self.elapsed.is_zero() {
            "No speech detected. Try again."
        } else {
            "Click the mic to start"
        }
    }
}

struct Soundline {
    recorder: Recorder,
    focus: FocusHandle,
    ticking: bool,
    input: Input,
}

impl Soundline {
    // Drive the meter while streaming, then sleep completely once the caption has faded.
    fn wake(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.ticking {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_millis(32)).await;
                let keep_running = this.update(cx, |ui, cx| {
                    let r = &mut ui.recorder;
                    r.poll();
                    ui.ticking = r.session.is_some() || r.finished.is_some() || r.copied.is_some();
                    cx.notify();
                    ui.ticking
                });
                if !keep_running.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.input.panel != Panel::Closed {
            return;
        }
        if self.recorder.session.is_none() && !self.input.allowed {
            self.input.panel = Panel::Consent;
            cx.notify();
            return;
        }
        let r = &mut self.recorder;
        if let Some(session) = &r.session {
            if r.stopping {
                return;
            }
            session.stop();
            r.stopping = true;
            r.freeze_timer();
        } else {
            r.error = None;
            r.draft.clear();
            r.session = Some(audio::start(self.input.selected.clone()));
        }
        self.wake(cx);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let r = &mut self.recorder;
        let text = format!("{} {}", r.history, r.draft);
        if !text.trim().is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.trim().to_owned()));
            r.copied = Some(Instant::now());
            self.wake(cx);
        }
    }
}

fn centered() -> Div {
    div().flex().items_center().justify_center()
}

fn bar(w: f32, h: f32, color: u32) -> Div {
    div().w(px(w)).h(px(h)).rounded_full().bg(rgb(color))
}

fn microphone() -> Div {
    let white = 0xffffff;
    centered()
        .relative()
        .size(px(68.))
        .child(
            div()
                .absolute()
                .top_0()
                .w(px(23.))
                .h(px(42.))
                .border(px(4.))
                .border_color(rgb(white))
                .rounded_full(),
        )
        .child(
            div()
                .absolute()
                .top(px(27.))
                .w(px(42.))
                .h(px(25.))
                .border(px(4.))
                .border_t_0()
                .border_color(rgb(white))
                .rounded_b(px(21.)),
        )
        .child(bar(4., 14., white).absolute().top(px(50.)))
        .child(bar(23., 4., white).absolute().top(px(62.)))
}

const BAR_SIZE: f32 = 5.;

fn wave_strength(live: bool, level: f32, stage_height: f32) -> f32 {
    let amplitude = if live { 40. + level * 165. } else { 100. };
    // The waveform shares the ring's row. Its peaks must never resize it.
    amplitude.min(stage_height - BAR_SIZE)
}

fn wave(count: usize, phase: f32, strength: f32, left: bool) -> Div {
    centered().gap(px(5.)).children((0..count).map(|n| {
        let i = if left { count - 1 - n } else { n } as f32;
        let f = 1. - i / count as f32;
        let y =
            f * (0.28 + 0.72 * (i * 1.74 + phase).sin().powi(2)) * (0.55 + 0.45 * (i * 0.38).cos());
        bar(BAR_SIZE, BAR_SIZE + y * strength, TEAL).opacity(f * 0.8)
    }))
}

impl Render for Soundline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.input.panel != Panel::Closed {
            return self.input_panel(cx).into_any_element();
        }
        let r = &self.recorder;
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let scale = (height / 720.).clamp(0.75, 1.1);
        let count = ((width.min(990.) - 264.) / 20.) as usize;
        let live = r.started.is_some();
        let active = r.session.is_some();
        let elapsed = r.started.map_or(Duration::ZERO, |t| t.elapsed());
        let seconds = (r.elapsed + elapsed).as_secs();
        let phase = elapsed.as_secs_f32() * 2.;
        let diameter = 140. * scale;
        let stage_height = diameter + 52.;
        let strength = wave_strength(live, r.level, stage_height);
        let opacity = r.finished.map_or(1., |t| {
            ((HOLD_SECONDS + FADE_SECONDS - t.elapsed().as_secs_f32()) / FADE_SECONDS).clamp(0., 1.)
        });
        let font = (width * 0.036).clamp(23., 40.) * scale;
        let font = if r.caption.chars().count() > 85 {
            font.min(24. * scale)
        } else {
            font
        };
        let mic = centered()
            .size(px(diameter))
            .bg(rgb(TEAL))
            .rounded_full()
            .when_else(
                active,
                |el| el.child(div().size(px(44.)).rounded_lg().bg(rgb(0xffffff))),
                |el| el.child(microphone()),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .bg(rgb(0xfcfefd))
            .font_family("Segoe UI")
            .text_color(rgb(INK))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|ui, event: &KeyDownEvent, window, cx| {
                if !event.is_held {
                    match event.keystroke.key.as_str() {
                        "space" => ui.toggle(cx),
                        "," if event.keystroke.modifiers.control => open_hotwords(window),
                        "c" if event.keystroke.modifiers.control => ui.copy(cx),
                        _ => {}
                    }
                }
            }))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(width * 0.05))
                    .h(px(76. * scale))
                    .child(
                        centered()
                            .gap(px(11.))
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child(
                                centered()
                                    .gap(px(3.))
                                    .children([9., 21., 32., 16., 9.].map(|h| bar(4., h, TEAL))),
                            )
                            .child("Soundline"),
                    )
                    .child(
                        centered()
                            .gap(px(7.))
                            .text_size(px(14.))
                            .text_color(rgb(MUTED))
                            .child(bar(8., 8., TEAL))
                            .child("On-device")
                            .child(
                                centered()
                                    .id("hotword-settings")
                                    .size(px(36.))
                                    .rounded_full()
                                    .cursor_pointer()
                                    .font_family("Segoe MDL2 Assets")
                                    .text_size(px(19.))
                                    .hover(|s| s.bg(rgb(0xe6faf5)).text_color(rgb(INK)))
                                    .on_click(|_, window, _| open_hotwords(window))
                                    .child("\u{e713}"),
                            ),
                    ),
            )
            .child(
                centered()
                    .h(px(stage_height))
                    .flex_none()
                    .mt(px(50. * scale))
                    .gap(px(14.))
                    .child(wave(count, phase - 2., strength, true))
                    .child(
                        centered()
                            .size(px(stage_height))
                            .rounded_full()
                            .bg(rgb(0xeffbf8))
                            .child(
                                centered()
                                    .size(px(diameter + 24.))
                                    .rounded_full()
                                    .bg(rgb(0xdff8f2))
                                    .id("mic")
                                    .cursor_pointer()
                                    .hover(|el| el.bg(rgb(0xbef4e8)))
                                    .on_click(cx.listener(|ui, _, _, cx| ui.toggle(cx)))
                                    .child(mic),
                            ),
                    )
                    .child(wave(count, phase + 2., strength, false)),
            )
            .child(
                div()
                    .mt(px(30. * scale))
                    .px_5()
                    .text_center()
                    .text_size(px(if r.error.is_some() { 16. } else { 26. * scale }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(r.status().to_owned()),
            )
            .child(
                div()
                    .mt_1()
                    .text_size(px(18.))
                    .text_color(rgb(if live { 0x007961 } else { MUTED }))
                    .child(format!("{:02}:{:02}", seconds / 60, seconds % 60)),
            )
            .child(
                div()
                    .id("input")
                    .mt_2()
                    .max_w(px(width - 48.))
                    .truncate()
                    .text_color(rgb(MUTED))
                    .text_size(px(14.))
                    .py_1()
                    .px_3()
                    .rounded_lg()
                    .when(!active, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(rgb(0xe6faf5)))
                            .on_click(cx.listener(|ui, _, _, cx| {
                                ui.input.open_picker();
                                cx.notify();
                            }))
                    })
                    .child(format!(
                        "{}{}",
                        self.input
                            .selected
                            .as_deref()
                            .unwrap_or("Windows default microphone"),
                        if active { "" } else { "  ▾" }
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .max_w(px(930.))
                    .px_5()
                    .mt(px(12. * scale))
                    .opacity(opacity)
                    .text_center()
                    .text_size(px(font))
                    .font_weight(FontWeight::MEDIUM)
                    .overflow_hidden()
                    .child(r.caption.clone()),
            )
            .when(!r.history.is_empty() || !r.draft.is_empty(), |view| {
                view.child(
                    centered()
                        .gap_3()
                        .mb_5()
                        .text_color(rgb(MUTED))
                        .text_size(px(15.))
                        .child(
                            div()
                                .id("copy")
                                .rounded_lg()
                                .px_3()
                                .py_2()
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(0xe6faf5)))
                                .on_click(cx.listener(|ui, _, _, cx| ui.copy(cx)))
                                .child(if r.copied.is_some() {
                                    "Copied"
                                } else {
                                    "Copy all"
                                }),
                        )
                        .child(
                            div()
                                .id("clear")
                                .rounded_lg()
                                .px_3()
                                .py_2()
                                .when_else(
                                    active,
                                    |s| s.opacity(0.5),
                                    |s| {
                                        s.cursor_pointer().hover(|s| s.bg(rgb(0xe6faf5))).on_click(
                                            cx.listener(|ui, _, _, cx| {
                                                ui.recorder = Recorder::default();
                                                cx.notify();
                                            }),
                                        )
                                    },
                                )
                                .child("Clear"),
                        ),
                )
            })
            .into_any_element()
    }
}

fn open_hotwords(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win) = handle.as_raw()
    {
        // Keep GPUI polling the recorder while the native dialog runs its message loop.
        let owner = win.hwnd.get();
        std::thread::spawn(move || dialog::show(owner as _));
    }
}

fn neutral_title_bar(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::*;
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return;
    };
    // DWM uses COLORREF (BGR). Older Windows versions ignore these attributes.
    for (attribute, color) in [
        (DWMWA_CAPTION_COLOR, 0x00fd_fefcu32),
        (DWMWA_TEXT_COLOR, 0x0028_2c14),
        (DWMWA_BORDER_COLOR, 0x00dc_dcdc),
    ] {
        // SAFETY: GPUI owns the live HWND. DWM reads a DWORD synchronously.
        unsafe {
            DwmSetWindowAttribute(
                win.hwnd.get() as _,
                attribute as u32,
                std::ptr::from_ref(&color).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        cx.on_window_closed(|cx| cx.quit()).detach();
        let bounds = Bounds::centered(None, size(px(960.), px(680.)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Soundline".into()),
                    ..Default::default()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(420.), px(540.))),
                ..Default::default()
            },
            |window, cx| {
                neutral_title_bar(window);
                cx.new(|cx| {
                    let focus = cx.focus_handle();
                    window.focus(&focus);
                    Soundline {
                        recorder: Recorder::default(),
                        focus,
                        ticking: false,
                        input: Input::load(),
                    }
                })
            },
        )
        .expect("Could not open Soundline");
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_fits_ring_at_all_window_scales() {
        for scale in [0.75, 680. / 720., 1., 1.1] {
            let height = 140. * scale + 52.;
            for level in [0., 0.5, 1., 1.25] {
                assert!(BAR_SIZE + wave_strength(true, level, height) <= height);
            }
            assert!(wave_strength(true, 1., height) > wave_strength(true, 0., height));
        }
    }

    #[test]
    fn shows_current_sentence_and_preserves_copy_history() {
        let mut r = Recorder::default();
        r.receive_caption("One. Two.".into(), false);
        assert_eq!(r.caption, "Two.");
        r.receive_caption("One. Two.".into(), true);
        r.receive_caption("Three?".into(), false);
        assert_eq!(r.caption, "Three?");
        assert!(r.finished.is_none());
        r.receive_caption("Three more.".into(), true);
        assert_eq!(r.history, "One. Two. Three more.");
        assert_eq!(r.caption, "Three more.");
        r.finished = Some(Instant::now() - Duration::from_millis(2400));
        r.poll();
        assert!(r.caption.is_empty());
        assert_eq!(current_sentence("It is 3.14."), "It is 3.14.");
    }
}
