use eframe::egui;
use std::collections::HashSet;
use std::sync::Arc;

use ld_core::i18n::{t, t_fmt};
use ld_core::languages::TARGETS;
use ld_core::phrases::{ChatSummary, PhraseBook, Recap, MASTERED};

pub fn recap_lang_options() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    for tl in TARGETS {
        let code = if tl.code.starts_with("zh") { "zh" } else { tl.code };
        if out.iter().any(|(c, _)| *c == code) {
            continue;
        }
        let name = if code == "zh" { "Chinese" } else { tl.name };
        out.push((code, name));
    }
    out
}

pub fn recap_lang_label(code: &str) -> String {
    recap_lang_options()
        .into_iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| t(n))
        .unwrap_or_else(|| code.to_string())
}

#[derive(Default)]
pub struct RecapState {
    pub open: bool,
    pub recap: Option<Recap>,
    pub marked_known: HashSet<String>,
    pub undo_order: Vec<(String, String)>, // (key, term)
    /// the AI summary of the last game's chat (when the player turned it on)
    pub summary: Option<ChatSummary>,
}

impl RecapState {
    pub fn show_recap(&mut self, recap: Option<Recap>) {
        self.recap = recap;
        self.marked_known.clear();
        self.undo_order.clear();
        self.open = true;
    }

    pub fn draw(&mut self, ctx: &egui::Context, book: &Arc<PhraseBook>) {
        egui::TopBottomPanel::bottom("recap_footer").show(ctx, |ui| {
            ui.add_space(4.0);
            let ignored = book.ignored_langs();
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(t("Don't include a language:")).small());
                egui::ComboBox::from_id_salt("recap_exclude_lang")
                    .selected_text(t("Choose a language…"))
                    .show_ui(ui, |ui| {
                        for (code, name) in recap_lang_options() {
                            if ignored.iter().any(|x| x == code) {
                                continue;
                            }
                            if ui.selectable_label(false, t(name)).clicked() {
                                book.set_lang_ignored(code, true);
                            }
                        }
                    });
                for code in &ignored {
                    if ui
                        .small_button(recap_lang_label(code))
                        .on_hover_text(t("Click to include it again"))
                        .clicked()
                    {
                        book.set_lang_ignored(code, false);
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Close")).clicked() {
                        self.open = false;
                    }
                });
            });
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            let title = match self.recap.as_ref().map(|r| r.when.as_str()).filter(|w| !w.is_empty()) {
                Some(w) => format!("{} — {}", t("Last game's phrases"), w),
                None => t("Last game's phrases"),
            };
            if let Some(sum) = &self.summary {
                ui.heading(t("Chat summary"));
                ui.add_space(4.0);
                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    match sum {
                        ChatSummary::Writing => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(t("Writing the summary of the game's chat…"));
                            });
                        }
                        ChatSummary::Text(s) => {
                            ui.label(s);
                        }
                        ChatSummary::Failed(why) => {
                            ui.label(
                                egui::RichText::new(t_fmt("No summary this time: {why}", &[("why", why)])).weak(),
                            );
                        }
                    }
                });
                ui.add_space(10.0);
            }
            ui.heading(title);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(t_fmt(
                    "The words and phrases your teammates and opponents used most, to learn a little of their language. Each one leaves the recap once you have seen it {n} times.",
                    &[("n", &MASTERED.to_string())],
                ))
                .weak(),
            );
            ui.add_space(8.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                let Some(recap) = self.recap.clone() else {
                    ui.label(t("No foreign phrases were seen in the last game."));
                    return;
                };

                let visible_cards: Vec<_> = recap
                    .cards
                    .iter()
                    .filter(|c| !self.marked_known.contains(&c.key) && !book.is_lang_ignored(&c.lang))
                    .collect();

                if visible_cards.is_empty() && recap.retired.is_empty() {
                    ui.label(t("No foreign phrases were seen in the last game."));
                    return;
                }

                for card in visible_cards {
                    ui.group(|ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(&card.term).strong().size(17.0));
                            if !card.reading.is_empty() {
                                ui.label(egui::RichText::new(format!("[{}]", card.reading)).weak());
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let badge = if card.mastered {
                                    t("Mastered: it leaves the recap now")
                                } else {
                                    t_fmt(
                                        "Seen {n} of {total} times",
                                        &[
                                            ("n", &card.seen.to_string()),
                                            ("total", &MASTERED.to_string()),
                                        ],
                                    )
                                };
                                ui.label(egui::RichText::new(badge).small().weak());
                            });
                        });

                        if !card.literal.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(t("Word by word:"));
                                ui.label(&card.literal);
                            });
                        }
                        if !card.meaning.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(t("Meaning:"));
                                ui.label(&card.meaning);
                            });
                        }
                        if !card.note.is_empty() {
                            ui.label(egui::RichText::new(&card.note).small().weak());
                        }
                        if !card.example.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(t("In your game:"));
                                if let Some(tr) = card.example_tr.as_deref().filter(|s| !s.is_empty() && *s != card.example) {
                                    ui.label(format!("“{}” → {}", card.example, tr));
                                } else {
                                    ui.label(format!("“{}”", card.example));
                                }
                            });
                        }

                        ui.add_space(2.0);
                        if ui.small_button(t("I know this: don't show it again")).clicked() {
                            book.set_known(&card.key, true);
                            self.marked_known.insert(card.key.clone());
                            self.undo_order.push((card.key.clone(), card.term.clone()));
                        }
                    });
                    ui.add_space(6.0);
                }

                if !self.undo_order.is_empty() {
                    let terms = self
                        .undo_order
                        .iter()
                        .map(|(_, s)| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(t_fmt("You know: {words}", &[("words", &terms)]))
                                .small()
                                .weak(),
                        );
                        if ui.small_button(t("Undo")).clicked() {
                            if let Some((key, _)) = self.undo_order.pop() {
                                book.set_known(&key, false);
                                self.marked_known.remove(&key);
                            }
                        }
                    });
                    ui.add_space(4.0);
                }

                if !recap.retired.is_empty() {
                    ui.label(
                        egui::RichText::new(t_fmt(
                            "Mastered: {words}",
                            &[("words", &recap.retired.join(", "))],
                        ))
                        .small()
                        .weak(),
                    );
                }
            });
        });
    }
}
