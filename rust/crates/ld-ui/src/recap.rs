use eframe::egui;
use std::collections::HashSet;
use std::sync::Arc;

use ld_core::i18n::{t, t_fmt};
use ld_core::phrases::{PhraseBook, Recap, MASTERED};

#[derive(Default)]
pub struct RecapState {
    pub open: bool,
    pub recap: Option<Recap>,
    pub marked_known: HashSet<String>,
    pub undo_order: Vec<(String, String)>, // (key, term)
}

impl RecapState {
    pub fn show_recap(&mut self, recap: Option<Recap>) {
        self.recap = recap;
        self.marked_known.clear();
        self.undo_order.clear();
        self.open = true;
    }

    pub fn draw(&mut self, ctx: &egui::Context, book: &Arc<PhraseBook>) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let title = match self.recap.as_ref().map(|r| r.when.as_str()).filter(|w| !w.is_empty()) {
                Some(w) => format!("{} — {}", t("Last game's phrases"), w),
                None => t("Last game's phrases"),
            };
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

            egui::ScrollArea::vertical().max_height(ui.available_height() - 42.0).show(ui, |ui| {
                let Some(recap) = self.recap.clone() else {
                    ui.label(t("No foreign phrases were seen in the last game."));
                    return;
                };

                if recap.cards.is_empty() && recap.retired.is_empty() {
                    ui.label(t("No foreign phrases were seen in the last game."));
                    return;
                }

                for card in &recap.cards {
                    if self.marked_known.contains(&card.key) {
                        continue;
                    }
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

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Close")).clicked() {
                        self.open = false;
                    }
                });
            });
        });
    }
}
