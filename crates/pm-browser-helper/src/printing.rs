//! Printing a page to a PDF in the Downloads folder.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use pm_browser::chrome::PageReport;
use pm_browser::wire::Event;
use serde_json::{Value, json};

use crate::control::Reporter;
use crate::{cdp, downloads, state};

/// Tells the window how printing `page` went: the file, or why there is none.
fn report(reporter: &Reporter, page: u32, path: &str, error: &str) {
    reporter.send(&Event::Chrome {
        page,
        report: PageReport::Printed {
            path: path.to_string(),
            error: error.to_string(),
        },
    });
}

/// Prints `page` to a PDF in the Downloads folder, under a name nothing else has, opens it, and tells the window where it went.
pub fn print(reporter: &Reporter, page: u32) {
    let reporter = reporter.clone();
    cdp::send(
        page,
        "Page.printToPDF",
        &json!({ "printBackground": true }),
        move |reply| {
            let bytes = reply.and_then(|reply| {
                let data = reply
                    .get("data")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "the engine gave no document".to_string())?;
                STANDARD.decode(data).map_err(|error| error.to_string())
            });
            let title = state::with(page, |state| state.title.clone());
            let title = if title.trim().is_empty() {
                "page"
            } else {
                title.trim()
            };
            let saved = bytes.and_then(|bytes| {
                let target = downloads::reserve(
                    &downloads::folder(),
                    &downloads::safe_name(&format!("{title}.pdf")),
                )
                .map_err(|error| error.to_string())?;
                std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
                Ok(target)
            });
            match saved {
                Ok(target) => {
                    report(&reporter, page, &target.to_string_lossy(), "");
                    downloads::open_path(&target);
                }
                Err(error) => report(&reporter, page, "", &error),
            }
        },
    );
}
