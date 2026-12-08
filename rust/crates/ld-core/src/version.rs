pub const APP_NAME: &str = "LanguageDiff";
pub const APP_ID: &str = "LanguageDiff";
pub const VERSION: &str = "0.4.0.10";
pub const SUPPORT: &str = "bugreport@yoonsa.ng";
pub const REPORT_URL: &str = "https://report.yoonsa.ng/v1/report";

pub fn report_subject() -> String {
    format!("[{APP_NAME} {VERSION}] Bug report")
}
