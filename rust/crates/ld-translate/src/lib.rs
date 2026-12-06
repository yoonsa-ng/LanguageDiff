pub mod ai;
pub mod m2m_onnx;
pub mod offline;
pub mod opus_onnx;
pub mod online;
pub mod report_send;
pub mod summary;

pub use online::{Endpoints, Translator};

pub fn http_agent(timeout: std::time::Duration, user_agent: &str) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout(timeout)
        .user_agent(user_agent);
    if let Ok(tls) = native_tls::TlsConnector::new() {
        builder = builder.tls_connector(std::sync::Arc::new(tls));
    }
    builder.build()
}
