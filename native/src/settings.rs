use super::{INK, MUTED, Soundline, audio, centered};
use gpui::{Context, Div, FontWeight, KeyDownEvent, div, prelude::*, px, rgb};
use std::{env, fs, path::PathBuf};

#[derive(Default, PartialEq)]
pub enum Panel {
    #[default]
    Closed,
    Consent,
    Choose,
    Devices,
}

#[derive(Default)]
pub struct Input {
    pub allowed: bool,
    pub selected: Option<String>,
    pub panel: Panel,
    devices: Vec<String>,
}

impl Input {
    fn file() -> Option<PathBuf> {
        Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Soundline/microphone.txt"))
    }

    fn parse(text: &str) -> Self {
        let Some(name) = text.strip_prefix("allow\n") else {
            return Self::default();
        };
        Self {
            allowed: true,
            selected: (!name.is_empty()).then(|| name.to_owned()),
            ..Self::default()
        }
    }

    pub fn load() -> Self {
        Self::file()
            .and_then(|p| fs::read_to_string(p).ok())
            .map(|s| Self::parse(&s))
            .unwrap_or_default()
    }

    fn save(&self) -> std::io::Result<()> {
        let path = Self::file().ok_or_else(|| std::io::Error::other("Missing local app folder"))?;
        fs::create_dir_all(path.parent().unwrap())?;
        if self.allowed {
            fs::write(
                path,
                format!("allow\n{}", self.selected.as_deref().unwrap_or("")),
            )
        } else {
            fs::write(path, "deny")
        }
    }

    pub fn open_picker(&mut self) {
        if self.allowed {
            self.devices = audio::input_devices();
            self.panel = Panel::Devices;
        } else {
            self.panel = Panel::Choose;
        }
    }
}

fn action(text: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(text)
        .px_4()
        .py_2()
        .rounded_lg()
        .cursor_pointer()
        .text_color(rgb(MUTED))
        .hover(|s| s.bg(rgb(0xe6faf5)))
        .child(text)
}

impl Soundline {
    fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.input.panel = Panel::Closed;
        cx.notify();
    }

    fn save_input(&mut self, cx: &mut Context<Self>) {
        self.recorder.error = self
            .input
            .save()
            .err()
            .map(|_| "Could not save microphone preferences.".into());
        self.dismiss(cx);
    }

    pub fn input_panel(&self, cx: &mut Context<Self>) -> Div {
        let devices = self.input.panel == Panel::Devices;
        let heading = if devices {
            "Choose a microphone"
        } else {
            "Allow microphone access?"
        };
        let back = action(if devices { "Back" } else { "Not now" })
            .on_click(cx.listener(|ui, _, _, cx| ui.dismiss(cx)));
        let view = centered()
            .size_full()
            .flex_col()
            .gap_5()
            .px_5()
            .bg(rgb(0xfcfefd))
            .text_color(rgb(INK))
            .font_family("Segoe UI")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|ui, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    ui.dismiss(cx)
                }
            }))
            .child(
                div()
                    .text_size(px(25.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(heading),
            );
        if !devices {
            let record = self.input.panel == Panel::Consent;
            return view.child(div().max_w(px(460.)).text_center().text_color(rgb(MUTED))
                .child("Soundline uses your microphone for live captions on this PC. Audio stays on your device. You can revoke access from the microphone menu."))
                .child(centered().gap_3().child(back).child(
                    action(if record {"Allow and start"} else {"Allow and choose"})
                        .bg(rgb(0x007961)).text_color(rgb(0xffffff)).hover(|s| s.bg(rgb(0x005d4b)))
                        .on_click(cx.listener(move |ui,_,_,cx| {
                            ui.input.allowed = true;
                            ui.save_input(cx);
                            if record {ui.toggle(cx)} else {ui.input.open_picker()}
                        }))));
        }
        let choices = std::iter::once(None).chain(self.input.devices.iter().cloned().map(Some));
        view.child(
            div()
                .id("devices")
                .overflow_y_scroll()
                .max_h(px(295.))
                .w_full()
                .max_w(px(520.))
                .children(choices.enumerate().map(|(i, name)| {
                    div()
                        .id(("device", i))
                        .px_4()
                        .py_2()
                        .rounded_lg()
                        .cursor_pointer()
                        .when(name == self.input.selected, |s| s.bg(rgb(0xdff8f2)))
                        .hover(|s| s.bg(rgb(0xe6faf5)))
                        .child(
                            name.clone()
                                .unwrap_or_else(|| "Windows default microphone".into()),
                        )
                        .on_click(cx.listener(move |ui, _, _, cx| {
                            ui.input.selected = name.clone();
                            ui.save_input(cx);
                        }))
                })),
        )
        .child(
            centered()
                .gap_3()
                .child(back)
                .child(
                    action("Revoke access").on_click(cx.listener(|ui, _, _, cx| {
                        ui.input = Input::default();
                        ui.save_input(cx);
                    })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_requires_explicit_grant() {
        for value in ["", "deny", "allow", "unrecognized"] {
            let mut input = Input::parse(value);
            assert!(!input.allowed);
            input.open_picker();
            assert!(input.panel == Panel::Choose);
        }
        assert!(Input::parse("allow\n").allowed);
        assert_eq!(Input::parse("allow\nMic").selected.as_deref(), Some("Mic"));
    }
}
