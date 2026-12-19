//! Saving exported traces on this machine, where the reader picks.

/// Asks the reader where on this machine to save `text`, traces as JSON lines, offering
/// `crab-traces-<time>.jsonl` in the downloads folder, writes it there and returns the file's
/// path; the traces come from the server, which may be another machine.
///
/// # Errors
///
/// When the reader dismisses the dialog, or the file cannot be written.
pub(crate) fn save_export(text: &str) -> Result<String, String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let mut dialog = rfd::FileDialog::new()
        .set_title("Export traces")
        .set_file_name(format!("crab-traces-{stamp}.jsonl"))
        .add_filter("JSON lines", &["jsonl"]);
    if let Some(folder) = pm_store::downloads_folder() {
        dialog = dialog.set_directory(folder);
    }
    let path = dialog
        .save_file()
        .ok_or_else(|| "no file was picked".to_owned())?;
    std::fs::write(&path, text).map_err(|error| error.to_string())?;
    Ok(path.to_string_lossy().into_owned())
}
