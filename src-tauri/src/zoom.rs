//! The zoom of the whole window, for a user who finds the text too small.
//! The web view's own zoom scales text, panels and formulas together, as a
//! browser does. Lemat keeps it in `zoom.json` in its settings folder, so
//! that it survives a restart.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

const STEP: f64 = 0.1;
const SMALLEST: f64 = 0.7;
const LARGEST: f64 = 2.5;

pub enum Change {
    In,
    Out,
    Reset,
}

/// The zoom now; 1.0 is the normal size.
pub struct Zoom(Mutex<f64>);

fn file(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("zoom.json"))
}

/// The next zoom, in steps of a tenth, within the limits.
pub fn next(now: f64, change: Change) -> f64 {
    let wanted = match change {
        Change::In => now + STEP,
        Change::Out => now - STEP,
        Change::Reset => 1.0,
    };
    (wanted.clamp(SMALLEST, LARGEST) * 10.0).round() / 10.0
}

/// Reads the saved zoom and gives it to the window. A missing or broken
/// file means the normal size.
pub fn start(app: &AppHandle) {
    let saved = file(app)
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["zoom"].as_f64())
        .map(|zoom| zoom.clamp(SMALLEST, LARGEST))
        .unwrap_or(1.0);
    app.manage(Zoom(Mutex::new(saved)));
    apply(app, saved);
}

pub fn change(app: &AppHandle, change: Change) {
    let zoom = {
        let state = app.state::<Zoom>();
        let mut zoom = state.0.lock().unwrap();
        *zoom = next(*zoom, change);
        *zoom
    };
    apply(app, zoom);
    if let Some(path) = file(app) {
        let text = serde_json::json!({ "zoom": zoom }).to_string();
        let saved = path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, text));
        if let Err(e) = saved {
            eprintln!("lemat: cannot save {}: {e}", path.display());
        }
    }
}

fn apply(app: &AppHandle, zoom: f64) {
    if let Some(window) = app.get_webview_window("main") {
        if let Err(e) = window.set_zoom(zoom) {
            eprintln!("lemat: cannot zoom the window: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_moves_in_tenths_within_limits() {
        assert_eq!(next(1.0, Change::In), 1.1);
        assert_eq!(next(1.1, Change::Out), 1.0);
        assert_eq!(next(2.5, Change::In), 2.5);
        assert_eq!(next(0.7, Change::Out), 0.7);
        assert_eq!(next(1.7, Change::Reset), 1.0);
    }
}
