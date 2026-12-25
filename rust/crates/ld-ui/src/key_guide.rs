use egui::{self, TextureHandle};
use std::collections::HashMap;

use crate::azure_regions::{display_label, normalize_region, REGIONS};
use crate::fonts::load_png_texture;
use crate::open_url;
use ld_core::i18n::{current, t, t_fmt};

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
        // for an AI service the second field is the company, not an Azure region
        self.region_input = if is_ai(service) { "gemini".to_string() } else { normalize_region(current_region) };
    }

    /// Renders KeyGuide UI inside the given egui Context; returns Some((service, key, region))
    /// when the user confirms "Use this key".
    pub fn draw(&mut self, ctx: &egui::Context) -> Option<(String, String, String)> {
        let mut applied = None;
        let name = guide_name(&self.service);

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(t_fmt("Get a free {name} key", &[("name", &name)]));
            ui.add_space(4.0);
            ui.label(t("Follow the steps in order. Each button opens the page in your browser; come back here for the next step."));
            ui.add_space(6.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                let steps = guide_steps(&self.service);
                let paste_num = (steps.len() + 1).to_string();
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

                        // the same page in the window's language; in English where that picture is missing
                        let lang = current();
                        let tex_key = format!("{lang}/{}_{step_num}", self.service);
                        if !self.textures.contains_key(&tex_key) {
                            let dir = ld_core::app_data_dir().join("guide");
                            let tex = [lang.as_str(), "en"].iter().find_map(|l| {
                                let path = dir.join(l).join(format!("{}_{step_num}.png", self.service));
                                load_png_texture(ctx, &format!("guide_{tex_key}"), &path)
                            });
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
                                open_url(&u);
                            }
                        }
                    });
                    ui.add_space(6.0);
                }

                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.strong(t_fmt(
                        "Step {n}: {title}",
                        &[("n", &paste_num), ("title", &t("Paste the key"))],
                    ));
                    ui.add_space(4.0);
                    egui::Grid::new("guide_paste_grid").num_columns(2).show(ui, |ui| {
                        if is_ai(&self.service) {
                            ui.label(t("Company:"));
                            let shown = ld_translate::ai::vendor(&self.region_input).1;
                            egui::ComboBox::from_id_salt("guide_ai_vendor").selected_text(shown).show_ui(ui, |ui| {
                                for v in ld_translate::ai::VENDORS.iter().filter(|v| v.0 != "custom") {
                                    ui.selectable_value(&mut self.region_input, v.0.to_string(), v.1);
                                }
                            });
                            ui.end_row();
                        }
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
                        egui::RichText::new(t("The key goes into the settings and is tested there. It is saved automatically."))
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
                        let second = if is_ai(&self.service) {
                            self.region_input.clone()
                        } else {
                            normalize_region(&self.region_input)
                        };
                        applied = Some((self.service.clone(), self.key_input.trim().to_string(), second));
                        self.open = false;
                    }
                });
            });
        });

        applied
    }
}

/// "ai", "ai2", "ai3": the AI model services
pub fn is_ai(service: &str) -> bool {
    ld_translate::ai::SLOTS.contains(&service)
}

pub fn guide_name(service: &str) -> String {
    match service {
        "azure" => "Microsoft Azure Translator".to_string(),
        "google" => "Google Cloud Translate".to_string(),
        s if is_ai(s) => t("AI model"),
        _ => "DeepL".to_string(),
    }
}

/// How each site names the window's language in its addresses, so that a button opens the page its picture shows.
fn site_language(site: &str) -> &'static str {
    match (site, current().as_str()) {
        ("azure", "ko") => "ko-kr",
        ("azure", "es") => "es-es",
        ("azure", "pt") => "pt-br",
        ("azure", "ja") => "ja-jp",
        ("azure", "zh") => "zh-cn",
        ("azure", _) => "en-us",
        // the Azure portal wants the text's language and the numbers' and dates' one
        ("portal", "ko") => "ko.ko-kr",
        ("portal", "es") => "es.es-es",
        ("portal", "pt") => "pt-br.pt-br",
        ("portal", "ja") => "ja.ja-jp",
        ("portal", "zh") => "zh-hans.zh-cn",
        ("portal", _) => "en.en-us",
        ("google", "zh") => "zh-CN",
        (_, "ko") => "ko",
        (_, "es") => "es",
        (_, "pt") => "pt-BR",
        (_, "ja") => "ja",
        (_, "zh") => "zh",
        _ => "en",
    }
}

fn guide_steps(service: &str) -> Vec<(String, String, Option<String>)> {
    let site = site_language(service);
    if is_ai(service) {
        vec![
            (
                t("See which AI services are free right now"),
                t("Free plans come and go. This list is kept up to date by its makers and shows each service's free limits. Pick one that allows at least about 500 requests a day: an evening of games can use a few hundred. Two easy ones are Google Gemini (step 2) and Groq (step 3). Some free plans use what you send to improve their models: read the plan's terms."),
                Some("https://github.com/mnfst/awesome-free-llm-apis".to_string()),
            ),
            (
                t("Google Gemini: make a free key"),
                t("Sign in with a Google account, press \"Create API key\" and copy it. Below, choose Google Gemini as the company. Leave the model empty in the settings: the app uses a fast model that is in the free plan."),
                Some("https://aistudio.google.com/apikey".to_string()),
            ),
            (
                t("Or Groq: make a free key"),
                t("Sign up (a Google or GitHub account works), open \"API Keys\", press \"Create API Key\" and copy it. Below, choose Groq as the company. Leave the model empty in the settings: the app uses one in the free plan (1,000 requests a day)."),
                Some("https://console.groq.com/keys".to_string()),
            ),
        ]
    } else if service == "azure" {
        vec![
            (
                t("Make a free Microsoft Azure account"),
                t("Press \"Try Azure for free\" (or \"Pay as you go\") and sign in with a Microsoft account, or make one. Microsoft may ask for a phone number and a card to check you are a real person. The Translator's Free F0 plan you pick in the next step costs nothing on either: when its 2,000,000 characters a month are used up, it stops until the next month. Already have an Azure account? Skip this step."),
                Some(format!("https://azure.microsoft.com/{site}/free")),
            ),
            (
                t("Create a Translator"),
                t("The button opens the list of Translators: press \"+ Create\" to open the form. Fill it in:\n• Subscription: the one you have.\n• Resource group: \"Create new\", any name (for example languagediff).\n• Region: the one closest to you (for example East US).\n• Name: any name nobody has used yet (for example languagediff-yourname).\n• Pricing tier: Free F0.\nThen press \"Review + create\", and \"Create\"."),
                Some(format!(
                    "https://portal.azure.com/?l={}#view/Microsoft_Azure_ProjectOxford/CognitiveServicesHub/~/TextTranslation",
                    site_language("portal")
                )),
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
                Some(format!("https://console.cloud.google.com/projectcreate?hl={site}")),
            ),
            (
                t("Enable the Cloud Translation API"),
                t("Make sure your project is selected at the top, then press \"Enable\" on the Cloud Translation API page."),
                Some(format!("https://console.cloud.google.com/apis/library/translate.googleapis.com?hl={site}")),
            ),
            (
                t("Create and copy an API key"),
                t("Press \"+ Create Credentials\" at the top and choose \"API key\". Copy the key (starts with AIza). Recommended: click the key and restrict it to \"Cloud Translation API\" only."),
                Some(format!("https://console.cloud.google.com/apis/credentials?hl={site}")),
            ),
        ]
    } else {
        vec![
            (
                t("Sign up for DeepL's free Developer plan"),
                t("On the API plans, the free one is \"Developer\": press \"Sign up for free\" and make an account. It gives a one-time 1,000,000 characters; it is not a paid plan."),
                Some(format!("https://www.deepl.com/{site}/pro#developer")),
            ),
            (
                t("Copy the key"),
                t("In your DeepL account, open the \"API Keys\" tab and copy the key. Free keys end in :fx."),
                Some(format!("https://www.deepl.com/{site}/your-account/keys")),
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use ld_core::i18n::UI_LANGUAGES;

    /// A picture that is missing shows in English instead, so nobody would notice.
    #[test]
    fn every_language_has_its_own_pictures() {
        let dir = ld_core::app_data_dir().join("guide");
        for name in ["azure_1", "azure_2", "deepl_1", "google_1", "google_2", "google_3"] {
            let mut seen: Vec<(&str, Vec<u8>)> = Vec::new();
            for &(lang, _) in UI_LANGUAGES {
                let path = dir.join(lang).join(format!("{name}.png"));
                let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                if let Some((other, _)) = seen.iter().find(|(_, b)| *b == bytes) {
                    panic!("{name}: {lang} has the picture of {other}");
                }
                seen.push((lang, bytes));
            }
        }
    }
}
