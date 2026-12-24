use serde_json::Value;
use std::sync::mpsc;

use crate::open_url;
use ld_core::bugreport::{make_report_file, report_pics, show_in_explorer};
use ld_core::i18n::{t, t_fmt};
use ld_core::version::{report_subject, SUPPORT};
use ld_translate::report_send::send_report;

pub struct ReportState {
    pub open: bool,
    pub message: String,
    pub contact: String,
    pub include_log: bool,
    pub sending: bool,
    pub status_text: String,
    pub status_is_err: bool,
    pub saved_file: Option<String>,
    /// pictures the report will include (counted when the window opens)
    pics: Vec<std::path::PathBuf>,
    rx: Option<mpsc::Receiver<Result<(), String>>>,
}

impl Default for ReportState {
    fn default() -> Self {
        Self {
            open: false,
            message: String::new(),
            contact: String::new(),
            include_log: true,
            sending: false,
            status_text: String::new(),
            status_is_err: false,
            saved_file: None,
            pics: Vec::new(),
            rx: None,
        }
    }
}

impl ReportState {
    pub fn open_fresh(&mut self) {
        self.open = true;
        self.sending = false;
        self.status_text.clear();
        self.status_is_err = false;
        self.saved_file = None;
        self.pics = report_pics();
        self.rx = None;
    }

    pub fn draw(&mut self, ctx: &egui::Context, cfg: &Value, info_text: &str) {
        if !cfg["chat_pictures"].as_bool().unwrap_or(true) {
            self.pics.clear(); // the report leaves them out
        }
        if let Some(ref rx) = self.rx {
            if let Ok(res) = rx.try_recv() {
                self.sending = false;
                self.rx = None;
                match res {
                    Ok(()) => {
                        self.status_text = t("Sent. Thank you!");
                        self.status_is_err = false;
                    }
                    Err(err) => {
                        self.status_text = t_fmt(
                            "Could not send the report ({err}). Try again later, or save it to your Desktop and email it to {who}.",
                            &[("err", &err), ("who", SUPPORT)],
                        );
                        self.status_is_err = true;
                    }
                }
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(t("Report a problem"));
            ui.add_space(4.0);
            ui.label(t("Tell the developer what went wrong. The report is sent straight from the app: no email account needed."));
            ui.add_space(8.0);

            ui.label(t("What went wrong, and roughly when:"));
            ui.add(
                egui::TextEdit::multiline(&mut self.message)
                    .hint_text(t("What happened, and roughly when? For example: the overlay disappeared after I pressed Alt+Tab."))
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);

            ui.label(t("Your email (optional: only if you want a reply)"));
            ui.add(egui::TextEdit::singleline(&mut self.contact).desired_width(f32::INFINITY));
            ui.add_space(6.0);

            ui.checkbox(&mut self.include_log, t("Include the app's log and settings (recommended)"));
            ui.label(
                egui::RichText::new(t("The log contains chat lines the app read from your games, with pictures of the chat box and the overlay if \"Save chat pictures for bug reports\" is on. Your API keys are never included. Your Windows version and screen size are always sent."))
                    .small()
                    .weak(),
            );
            if self.include_log {
                ui.horizontal(|ui| {
                    let pics = self.pics.iter().filter(|p| p.extension().map(|x| x == "jpg").unwrap_or(false)).count();
                    if pics == 0 {
                        ui.label(egui::RichText::new(t("No chat pictures saved yet: they are taken during games while \"Save chat pictures for bug reports\" is on.")).small());
                    } else {
                        ui.label(egui::RichText::new(t_fmt("Pictures included: {n} of the chat box, each with one of the overlay.", &[("n", &pics.to_string())])).small());
                        if ui.small_button(t("Show the pictures")).clicked() {
                            if let Some(p) = self.pics.first() {
                                show_in_explorer(p);
                            }
                        }
                    }
                });
            }

            if !self.status_text.is_empty() {
                ui.add_space(6.0);
                let col = if self.status_is_err {
                    egui::Color32::from_rgb(220, 90, 90)
                } else {
                    egui::Color32::from_rgb(80, 200, 120)
                };
                ui.colored_label(col, &self.status_text);
            }

            if let Some(ref name) = self.saved_file {
                ui.add_space(6.0);
                ui.group(|ui| {
                    ui.label(t_fmt(
                        "A report was saved on your Desktop:\n{name}\n\nEmail this file to {who} with a few words about what went wrong and roughly when. \"Write the email\" opens your mail program with the address and subject filled in: attach the file yourself.\n\nThe report holds the app's log (including chat lines it read), your settings without your API keys, and your Windows version and screen size.",
                        &[("name", name), ("who", SUPPORT)],
                    ));
                    ui.horizontal(|ui| {
                        if ui.button(t("Write the email")).clicked() {
                            let body = t_fmt("(Please attach {name} from your Desktop.)", &[("name", name)]);
                            let mailto = format!(
                                "mailto:{SUPPORT}?subject={}&body={}",
                                urlencoding(&report_subject()),
                                urlencoding(&body),
                            );
                            open_url(&mailto);
                        }
                    });
                });
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.sending, egui::Button::new(t("Save to Desktop instead…"))).clicked() {
                    match make_report_file(cfg, self.include_log, info_text) {
                        Ok(path) => {
                            show_in_explorer(&path);
                            self.saved_file = path.file_name().map(|s| s.to_string_lossy().to_string());
                            self.status_text.clear();
                        }
                        Err(e) => {
                            self.status_text = t_fmt("Could not create the report: {err}", &[("err", &e.to_string())]);
                            self.status_is_err = true;
                        }
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Close")).clicked() {
                        self.open = false;
                    }
                    let send_lbl = if self.sending { t("Sending…") } else { t("Send") };
                    if ui.add_enabled(!self.sending, egui::Button::new(send_lbl)).clicked() {
                        let msg = self.message.trim().to_string();
                        let contact = self.contact.trim().to_string();
                        if msg.is_empty() {
                            self.status_text = t("Please describe the problem first.");
                            self.status_is_err = true;
                        } else if !contact.is_empty() && (!contact.contains('@') || !contact.contains('.')) {
                            self.status_text = t("That email address doesn't look right (or leave it empty).");
                            self.status_is_err = true;
                        } else {
                            self.sending = true;
                            self.status_text = t("Sending…");
                            self.status_is_err = false;
                            let (tx, rx) = mpsc::channel();
                            self.rx = Some(rx);
                            let cfg_c = cfg.clone();
                            let inc = self.include_log;
                            let info = info_text.to_string();
                            std::thread::spawn(move || {
                                let res = send_report(&cfg_c, &msg, &contact, inc, &info, None);
                                let _ = tx.send(res);
                                ld_core::wake::wake();
                            });
                        }
                    }
                });
            });
        });
    }
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
