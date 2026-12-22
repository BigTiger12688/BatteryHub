//! Offline request classification for the GitHub workflow. No HID access.
use batteryhub::hid::{RequestInterface, request_kind, request_match};
use serde::Deserialize;

#[derive(Deserialize)]
struct Report {
    vid: u16,
    pid: u16,
    layouts: Vec<RequestInterface>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report: Report = serde_json::from_reader(std::io::stdin().lock())?;
    let (status, drivers) = request_match(report.vid, report.pid, &report.layouts);
    let kind = request_kind(report.vid, report.pid);
    println!(
        "{}",
        serde_json::json!({"status":status,"drivers":drivers,"kind":kind})
    );
    Ok(())
}
