use eframe::egui::{self, TextureHandle};
use std::collections::HashMap;

use crate::azure_regions::{display_label, normalize_region, REGIONS};
use crate::fonts::load_png_texture;
use crate::open_url;
use ld_core::i18n::{t, t_fmt};

pub struct KeyGuideState {
    pub open: bool,
    pub service: String,
    pub key_input: String,
    pub region_input: String,
    textures: HashMap<String, Option<TextureHandle>>,
}

impl Default for KeyGuideState {
    fn default() -> Self {
        Self {
            open: false,
            service: "azure".to_string(),
            key_input: String::new(),
            region_input: String::new(),
            textures: HashMap::new(),
        }
    }
}

impl KeyGuideState {
    pub fn open_for(&mut self, service: &str, current_region: &str) {
        self.open = true;
        self.service = service.to_string();
        self.key_input.clear();
        self.region_input = normalize_region(current_region);
    }

    /// Renders KeyGuide UI inside the given egui Context; returns Some((service, key, region))
    /// when the user confirms "Use this key".
    pub fn draw(&mut self, ctx: &egui::Context) -> Option<(String, String, String)> {
        let mut applied = None;
        let name = match self.service.as_str() {
            "azure" => "Microsoft Azure Translator",
            "google" => "Google Cloud Translate",
            _ => "DeepL",
        };

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(t_fmt("Get a free {name} key", &[("name", name)]));
            ui.add_space(4.0);
            ui.label(t("Follow the steps in order. Each button opens the page in your browser; come back here for the next step."));
            ui.add_space(6.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                let steps = guide_steps(&self.service);
                for (idx, (title, body, url)) in steps.into_iter().enumerate() {
                    let step_num = idx + 1;
                    ui.group(|ui| {
                        ui.set_min_width(ui.available_width());
                        ui.strong(t_fmt(
                            "Step {n}: {title}",
                            &[("n", &step_num.to_string()), ("title", &title)],
                        ));
                        ui.add_space(3.0);
                        ui.label(body);

                        let tex_key = format!("{}_{}", self.service, step_num);
                        if !self.textures.contains_key(&tex_key) {
                            let path = ld_core::app_data_dir()
                                .join("guide")
                                .join(format!("{tex_key}.png"));
                            let tex = load_png_texture(ctx, &format!("guide_{tex_key}"), &path);
                            self.textures.insert(tex_key.clone(), tex);
                        }
                        if let Some(Some(tex)) = self.textures.get(&tex_key) {
                            ui.add_space(4.0);
                            let [tw, th] = tex.size();
                            let target_w = 560.0_f32.min(ui.available_width());
                            let target_h = target_w * (th as f32 / tw.max(1) as f32);
                            ui.image((tex.id(), egui::vec2(target_w, target_h)));
                        }

                        if let Some(u) = url {
                            ui.add_space(4.0);
                            if ui.button(t("Open this page")).clicked() {
                                open_url(u);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }

                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    let paste_num = if self.service == "azure" || self.service == "google" {
                        "4"
                    } else {
                        "3"
                    };
                    ui.strong(t_fmt(
                        "Step {n}: {title}",
                        &[("n", paste_num), ("title", &t("Paste the key"))],
                    ));
                    ui.add_space(4.0);
                    egui::Grid::new("guide_paste_grid").num_columns(2).show(ui, |ui| {
                        ui.label(t("Key:"));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.key_input)
                                .hint_text(t("Paste it here"))
                                .desired_width(360.0),
                        );
                        ui.end_row();

                        if self.service == "azure" {
                            ui.label(t("Region:"));
                            egui::ComboBox::from_id_salt("guide_azure_region")
                                .selected_text(display_label(&self.region_input))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut self.region_input, String::new(), t("Global (no region)"));
                                    for &(code, label) in REGIONS {
                                        ui.selectable_value(
                                            &mut self.region_input,
                                            code.to_string(),
                                            format!("{label} ({code})"),
                                        );
                                    }
                                });
                            ui.end_row();
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(t("The key goes into the settings and is tested there. Press Save in the settings to keep it."))
                            .small(),
                    );
                });
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("Cancel")).clicked() {
                        self.open = false;
                    }
                    let can_use = !self.key_input.trim().is_empty();
                    if ui.add_enabled(can_use, egui::Button::new(t("Use this key"))).clicked() {
                        applied = Some((
                            self.service.clone(),
                            self.key_input.trim().to_string(),
                            normalize_region(&self.region_input),
                        ));
                        self.open = false;
                    }
                });
            });
        });

        applied
    }
}

fn guide_steps(service: &str) -> Vec<(String, String, Option<&'static str>)> {
    if service == "azure" {
        vec![
            (
                t("Make a free Microsoft Azure account"),
                t("Press \"Try Azure for free\" (or \"Pay as you go\") and sign in with a Microsoft account, or make one. Microsoft may ask for a phone number and a card to check you are a real person. The Translator's Free F0 plan you pick in the next step costs nothing on either: when its 2,000,000 characters a month are used up, it stops until the next month. Already have an Azure account? Skip this step."),
                Some("https://azure.microsoft.com/free"),
            ),
            (
                t("Create a Translator"),
                t("The button opens the list of Translators: press \"+ Create\" to open the form. Fill it in:\n• Subscription: the one you have.\n• Resource group: \"Create new\", any name (for example languagediff).\n• Region: the one closest to you (for example East US).\n• Name: any name nobody has used yet (for example languagediff-yourname).\n• Pricing tier: Free F0.\nThen press \"Review + create\", and \"Create\"."),
                Some("https://portal.azure.com/#view/Microsoft_Azure_ProjectOxford/CognitiveServicesHub/~/TextTranslation"),
            ),
            (
                t("Copy the key and the region"),
                t("When it says \"Your deployment is complete\", press \"Go to resource\". Open \"Keys and Endpoint\" (in the menu on the left, under Resource Management). Copy KEY 1, and note the Location/Region (for example eastus): pick the same one below."),
                None,
            ),
        ]
    } else if service == "google" {
        vec![
            (
                t("Create a Google Cloud project"),
                t("Sign in with a Google account, enter any project name (for example languagediff), and press \"Create\". If prompted, link a billing account. Google Cloud gives 500,000 free characters every month; usage above 500,000/month is billed ($20 per million characters), so consider setting a quota cap or budget alert."),
                Some("https://console.cloud.google.com/projectcreate"),
            ),
            (
                t("Enable the Cloud Translation API"),
                t("Make sure your project is selected at the top, then press \"Enable\" on the Cloud Translation API page."),
                Some("https://console.cloud.google.com/apis/library/translate.googleapis.com"),
            ),
            (
                t("Create and copy an API key"),
                t("Press \"+ Create Credentials\" at the top and choose \"API key\". Copy the key (starts with AIza). Recommended: click the key and restrict it to \"Cloud Translation API\" only."),
                Some("https://console.cloud.google.com/apis/credentials"),
            ),
        ]
    } else {
        vec![
            (
                t("Sign up for DeepL's free Developer plan"),
                t("On the API plans, the free one is \"Developer\": press \"Sign up for free\" and make an account. It gives a one-time 1,000,000 characters; it is not a paid plan."),
                Some("https://www.deepl.com/en/pro#developer"),
            ),
            (
                t("Copy the key"),
                t("In your DeepL account, open the \"API Keys\" tab and copy the key. Free keys end in :fx."),
                Some("https://www.deepl.com/your-account/keys"),
            ),
        ]
    }
}
