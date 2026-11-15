use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use tauri::{Manager, PhysicalPosition, WebviewWindow, WebviewWindowBuilder};

const PILL_W: f64 = 440.0;
const PILL_H: f64 = 140.0;
const BOTTOM_INSET: f64 = 72.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub key: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayWindow {
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// False when the window manager did not report a position. That window
    /// is left where it is. It is not treated as off-screen.
    pub measured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assignment {
    pub label: String,
    pub screen_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayOp {
    Keep { label: String },
    /// Move an existing window to this physical top-left.
    Place { label: String, x: i32, y: i32 },
    Create { label: String, x: i32, y: i32 },
    Close { label: String },
}

fn scale_millis(scale: f64) -> i32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    (scale * 1000.0).round() as i32
}

impl Screen {
    pub fn new(x: i32, y: i32, width: u32, height: u32, scale: f64) -> Self {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        Self {
            // Origin is not part of the key. A Dock or menu-bar shift of a
            // pixel must not orphan the saved drag.
            key: format!("{width}x{height}@{}", scale_millis(scale)),
            x,
            y,
            width,
            height,
            scale,
        }
    }

    fn contains_point(&self, x: i32, y: i32) -> bool {
        let right = self.x.saturating_add(self.width as i32);
        let bottom = self.y.saturating_add(self.height as i32);
        x >= self.x && y >= self.y && x < right && y < bottom
    }

    fn contains_window(&self, window: &OverlayWindow) -> bool {
        if !window.measured {
            return false;
        }
        let cx = window.x.saturating_add((window.width / 2) as i32);
        let cy = window.y.saturating_add((window.height / 2) as i32);
        self.contains_point(cx, cy)
    }
}

pub fn is_overlay_label(label: &str) -> bool {
    label == "mic-overlay" || label.starts_with("mic-overlay-")
}

/// Bottom-center of a display, in physical pixels. Matches the single-screen pill.
pub fn anchor(screen: &Screen) -> (i32, i32) {
    let scale = if screen.scale.is_finite() && screen.scale > 0.0 {
        screen.scale
    } else {
        1.0
    };
    let width = (PILL_W * scale).round() as i32;
    let height = (PILL_H * scale).round() as i32;
    let inset = (BOTTOM_INSET * scale).round() as i32;
    let x = screen.x + (screen.width as i32 - width) / 2;
    let y = screen.y + screen.height as i32 - inset - height;
    (x, y)
}

fn collapsed_height(screen: &Screen) -> u32 {
    let scale = if screen.scale.is_finite() && screen.scale > 0.0 {
        screen.scale
    } else {
        1.0
    };
    (PILL_H * scale).round() as u32
}

/// A saved drag counts while any meaningful part of the collapsed pill still
/// intersects the display. The center of the full frame can sit past the edge
/// while the visible card is still on screen.
fn saved_point_visible(screen: &Screen, x: i32, y: i32) -> bool {
    let scale = if screen.scale.is_finite() && screen.scale > 0.0 {
        screen.scale
    } else {
        1.0
    };
    let width = (PILL_W * scale).round() as i32;
    let height = (PILL_H * scale).round() as i32;
    let left = x.max(screen.x);
    let top = y.max(screen.y);
    let right = (x + width).min(screen.x.saturating_add(screen.width as i32));
    let bottom = (y + height).min(screen.y.saturating_add(screen.height as i32));
    right - left > 48 && bottom - top > 24
}

fn target_position(screen: &Screen, saved: &HashMap<String, (i32, i32)>) -> (i32, i32) {
    if let Some(&(x, y)) = saved.get(&screen.key) {
        if saved_point_visible(screen, x, y) {
            return (x, y);
        }
    }
    anchor(screen)
}

fn near(a: i32, b: i32) -> bool {
    (a - b).unsigned_abs() <= 12
}

/// Top of a window whose bottom edge stays put while the sheet grows.
pub fn grown_origin(y: i32, old_height: i32, new_height: i32) -> i32 {
    y + old_height - new_height
}

/// When a pill is dragged onto a display that already has one, the two swap
/// screens so the dragged pill is not pulled back on the next sync.
pub fn note_drag(assignments: &mut Vec<Assignment>, label: &str, new_screen: &str) {
    let old = assignments
        .iter()
        .find(|assignment| assignment.label == label)
        .map(|assignment| assignment.screen_key.clone());
    if let Some(previous) = old.clone() {
        if previous != new_screen {
            if let Some(other) = assignments
                .iter_mut()
                .find(|assignment| assignment.label != label && assignment.screen_key == new_screen)
            {
                other.screen_key = previous;
            }
        }
    }
    if let Some(mine) = assignments
        .iter_mut()
        .find(|assignment| assignment.label == label)
    {
        mine.screen_key = new_screen.to_string();
    } else {
        assignments.push(Assignment {
            label: label.to_string(),
            screen_key: new_screen.to_string(),
        });
    }
}

fn next_label(taken: &HashSet<String>) -> String {
    if !taken.contains("mic-overlay") {
        return "mic-overlay".to_string();
    }
    let mut n = 2u32;
    loop {
        let label = format!("mic-overlay-{n}");
        if !taken.contains(&label) {
            return label;
        }
        n += 1;
        if n > 32 {
            return format!("mic-overlay-extra-{n}");
        }
    }
}

/// One pill per connected display.
///
/// A window stays on the display it is assigned to. A display with no pill
/// gets one. Extra pills are closed. A pill that has not been settled yet is
/// moved to the bottom center (or the spot the user last dragged it to).
pub fn plan_overlays(
    screens: &[Screen],
    windows: &[OverlayWindow],
    assignments: &[Assignment],
    saved: &HashMap<String, (i32, i32)>,
) -> (Vec<OverlayOp>, Vec<Assignment>) {
    if screens.is_empty() {
        return (Vec::new(), assignments.to_vec());
    }

    let mut ops = Vec::new();
    let mut next_assignments = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut taken_labels: HashSet<String> = windows.iter().map(|window| window.label.clone()).collect();

    for assignment in assignments {
        let Some(screen) = screens.iter().find(|screen| screen.key == assignment.screen_key) else {
            continue;
        };
        let Some(window) = windows.iter().find(|window| window.label == assignment.label) else {
            continue;
        };
        if !used.insert(window.label.clone()) {
            continue;
        }
        if !window.measured {
            ops.push(OverlayOp::Keep {
                label: window.label.clone(),
            });
            next_assignments.push(assignment.clone());
            continue;
        }
        let (x, y) = target_position(screen, saved);
        let on_screen = screen.contains_window(window);
        let collapsed = window.height.abs_diff(collapsed_height(screen)) <= 24;
        let drifted = saved.contains_key(&screen.key)
            && collapsed
            && (!near(window.x, x) || !near(window.y, y));
        if on_screen && !drifted {
            ops.push(OverlayOp::Keep {
                label: window.label.clone(),
            });
            next_assignments.push(assignment.clone());
        } else {
            ops.push(OverlayOp::Place {
                label: window.label.clone(),
                x,
                y,
            });
            next_assignments.push(assignment.clone());
        }
    }

    for screen in screens {
        if next_assignments.iter().any(|assignment| assignment.screen_key == screen.key) {
            continue;
        }
        let (x, y) = target_position(screen, saved);
        let on_screen = windows
            .iter()
            .find(|window| !used.contains(&window.label) && screen.contains_window(window));
        // A pill already sitting on another display belongs to that display.
        // Only a window that is on none of them can be moved here.
        let homeless = windows.iter().find(|window| {
            window.measured
                && !used.contains(&window.label)
                && screens.iter().all(|other| !other.contains_window(window))
        });
        if let Some(window) = on_screen.or(homeless) {
            used.insert(window.label.clone());
            ops.push(OverlayOp::Place {
                label: window.label.clone(),
                x,
                y,
            });
            next_assignments.push(Assignment {
                label: window.label.clone(),
                screen_key: screen.key.clone(),
            });
            continue;
        }
        if windows.iter().any(|window| !window.measured) {
            continue;
        }
        let label = next_label(&taken_labels);
        taken_labels.insert(label.clone());
        ops.push(OverlayOp::Create {
            label: label.clone(),
            x,
            y,
        });
        next_assignments.push(Assignment {
            label,
            screen_key: screen.key.clone(),
        });
    }

    for window in windows {
        if !used.contains(&window.label) {
            ops.push(OverlayOp::Close {
                label: window.label.clone(),
            });
        }
    }

    (ops, next_assignments)
}

static ASSIGNMENTS: Lazy<Mutex<Vec<Assignment>>> = Lazy::new(|| Mutex::new(Vec::new()));
static SAVED: Lazy<Mutex<HashMap<String, (i32, i32)>>> = Lazy::new(|| Mutex::new(load_saved()));
static WATCH_STARTED: AtomicBool = AtomicBool::new(false);
static SYNC_QUEUED: AtomicBool = AtomicBool::new(false);

fn positions_file() -> Option<std::path::PathBuf> {
    let dir = match std::env::consts::OS {
        "macos" => dirs::home_dir()?.join("Library/Application Support/VoiceFlow"),
        "windows" => dirs::config_dir()?.join("VoiceFlow"),
        "linux" => dirs::data_dir()?.join("voiceflow"),
        _ => dirs::home_dir()?.join(".voiceflow"),
    };
    Some(dir.join("overlay-positions.json"))
}

fn load_saved() -> HashMap<String, (i32, i32)> {
    let Some(path) = positions_file() else {
        return HashMap::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(raw) = serde_json::from_str::<HashMap<String, serde_json::Value>>(&text) else {
        return HashMap::new();
    };
    raw.into_iter()
        .filter_map(|(key, value)| {
            let x = value.get("x")?.as_i64()? as i32;
            let y = value.get("y")?.as_i64()? as i32;
            Some((key, (x, y)))
        })
        .collect()
}

fn store_saved(saved: &HashMap<String, (i32, i32)>) {
    let Some(path) = positions_file() else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let raw: HashMap<String, serde_json::Value> = saved
        .iter()
        .map(|(key, (x, y))| {
            (
                key.clone(),
                serde_json::json!({ "x": x, "y": y }),
            )
        })
        .collect();
    if let Ok(text) = serde_json::to_string(&raw) {
        let _ = std::fs::write(path, text);
    }
}

pub fn start_watch(app: tauri::AppHandle) {
    if WATCH_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    sync_overlays(&app);
    let watched = app.clone();
    std::thread::Builder::new()
        .name("voiceflow-screens".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            request_sync(watched.clone());
        })
        .ok();
}

fn request_sync(app: tauri::AppHandle) {
    if SYNC_QUEUED.swap(true, Ordering::SeqCst) {
        return;
    }
    crate::platform::defer_main(move || {
        SYNC_QUEUED.store(false, Ordering::SeqCst);
        sync_overlays(&app);
    });
}

pub fn sync_overlays(app: &tauri::AppHandle) {
    let Ok(monitors) = app.available_monitors() else {
        return;
    };
    if monitors.is_empty() {
        return;
    }
    let mut screens: Vec<Screen> = monitors
        .iter()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            Screen::new(
                position.x,
                position.y,
                size.width,
                size.height,
                monitor.scale_factor(),
            )
        })
        .collect();
    screens.sort_by(|a, b| (a.y, a.x).cmp(&(b.y, b.x)));
    stamp_screen_keys(&mut screens);

    let windows = snapshot_overlays(app);
    {
        let mut saved = SAVED.lock().unwrap();
        let before = saved.clone();
        adopt_legacy_positions(&screens, &mut saved);
        if *saved != before {
            store_saved(&saved);
        }
    }
    let saved = SAVED.lock().unwrap().clone();
    let previous = ASSIGNMENTS.lock().unwrap().clone();
    let (ops, next_assignments) = plan_overlays(&screens, &windows, &previous, &saved);
    *ASSIGNMENTS.lock().unwrap() = next_assignments;

    let show = crate::state::with_state(|state| state.settings.lock().unwrap().show_mic_widget);
    for op in ops {
        match op {
            OverlayOp::Keep { label } => {
                if let Some(window) = app.get_webview_window(&label) {
                    style_overlay(&window);
                    apply_visibility(&window, show);
                }
            }
            OverlayOp::Place { label, x, y } => {
                if let Some(window) = app.get_webview_window(&label) {
                    move_overlay(&window, x, y);
                    style_overlay(&window);
                    apply_visibility(&window, show);
                }
            }
            OverlayOp::Create { label, x, y } => {
                if let Err(err) = spawn_overlay(app, &label, x, y, show) {
                    log::warn!("Could not open the floating button on another display: {err}");
                    ASSIGNMENTS
                        .lock()
                        .unwrap()
                        .retain(|assignment| assignment.label != label);
                } else {
                    log::info!("Floating button opened on another display ({label})");
                }
            }
            OverlayOp::Close { label } => {
                if let Some(window) = app.get_webview_window(&label) {
                    let _ = window.close();
                }
            }
        }
    }
}

fn snapshot_overlays(app: &tauri::AppHandle) -> Vec<OverlayWindow> {
    let mut windows = Vec::new();
    for (label, window) in app.webview_windows() {
        if !is_overlay_label(&label) {
            continue;
        }
        let measured = match (window.outer_position(), window.outer_size()) {
            (Ok(position), Ok(size)) => Some((position.x, position.y, size.width, size.height)),
            _ => None,
        };
        let (x, y, width, height, measured) = match measured {
            Some((x, y, width, height)) => (x, y, width, height, true),
            None => (0, 0, 1, 1, false),
        };
        windows.push(OverlayWindow {
            label,
            x,
            y,
            width,
            height,
            measured,
        });
    }
    windows
}

fn spawn_overlay(
    app: &tauri::AppHandle,
    label: &str,
    x: i32,
    y: i32,
    show: bool,
) -> Result<(), String> {
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "mic-overlay")
        .cloned()
        .ok_or_else(|| "Overlay window config is missing".to_string())?;
    config.label = label.to_string();
    config.focus = false;
    config.focusable = false;
    config.visible = show;
    config.always_on_top = true;
    config.visible_on_all_workspaces = true;
    config.skip_taskbar = true;
    let window = WebviewWindowBuilder::from_config(app, &config)
        .map_err(|err| err.to_string())?
        .build()
        .map_err(|err| err.to_string())?;
    style_overlay(&window);
    apply_visibility(&window, show);
    // macOS often ignores the first move onto another display until the window is shown.
    move_overlay(&window, x, y);
    Ok(())
}

fn move_overlay(window: &WebviewWindow, x: i32, y: i32) {
    let position = PhysicalPosition::new(x, y);
    let _ = window.set_position(position);
    let _ = window.set_position(position);
}

pub fn prepare_all(app: &tauri::AppHandle) {
    for (label, window) in app.webview_windows() {
        if is_overlay_label(&label) {
            style_overlay(&window);
        }
    }
}

fn style_overlay(window: &WebviewWindow) {
    let _ = window.set_always_on_top(true);
    let _ = window.set_focusable(false);
    let _ = window.set_ignore_cursor_events(false);
    let _ = window.set_visible_on_all_workspaces(true);
}

fn apply_visibility(window: &WebviewWindow, show: bool) {
    let visible = window.is_visible().unwrap_or(false);
    if show && !visible {
        let _ = window.show();
    } else if !show && visible {
        let _ = window.hide();
    }
}

static IGNORE_SAVES_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

fn ignore_saves_briefly() {
    *IGNORE_SAVES_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_millis(400));
}

fn saves_are_ignored() -> bool {
    IGNORE_SAVES_UNTIL
        .lock()
        .unwrap()
        .map(|until| Instant::now() < until)
        .unwrap_or(false)
}

fn stamp_screen_keys(screens: &mut [Screen]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for screen in screens.iter() {
        *counts.entry(screen.key.clone()).or_insert(0) += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for screen in screens.iter_mut() {
        if counts.get(&screen.key).copied().unwrap_or(1) > 1 {
            let index = seen.entry(screen.key.clone()).or_insert(0);
            screen.key = format!("{}#{index}", screen.key);
            *index += 1;
        }
    }
}

fn parse_legacy_key(key: &str) -> Option<(i32, i32, u32, u32)> {
    let parts: Vec<&str> = key.split(',').collect();
    if parts.len() != 4 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
        parts[3].parse().ok()?,
    ))
}

fn adopt_legacy_positions(screens: &[Screen], saved: &mut HashMap<String, (i32, i32)>) {
    let legacy: Vec<String> = saved
        .keys()
        .filter(|key| parse_legacy_key(key).is_some())
        .cloned()
        .collect();
    for key in legacy {
        let Some((x, y, width, height)) = parse_legacy_key(&key) else {
            continue;
        };
        let Some(position) = saved.get(&key).copied() else {
            continue;
        };
        let mut best: Option<usize> = None;
        let mut best_dist = i64::MAX;
        for (index, screen) in screens.iter().enumerate() {
            if screen.width != width || screen.height != height || saved.contains_key(&screen.key) {
                continue;
            }
            let dist = (screen.x as i64 - x as i64).abs() + (screen.y as i64 - y as i64).abs();
            if dist < best_dist {
                best_dist = dist;
                best = Some(index);
            }
        }
        if let Some(index) = best {
            saved.insert(screens[index].key.clone(), position);
        }
    }
}

fn screens_for(monitors: &[tauri::Monitor]) -> Vec<Screen> {
    let mut screens: Vec<Screen> = monitors
        .iter()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            Screen::new(
                position.x,
                position.y,
                size.width,
                size.height,
                monitor.scale_factor(),
            )
        })
        .collect();
    screens.sort_by(|a, b| (a.y, a.x).cmp(&(b.y, b.x)));
    stamp_screen_keys(&mut screens);
    screens
}

pub fn hide_all(app: &tauri::AppHandle) {
    for (label, window) in app.webview_windows() {
        if is_overlay_label(&label) {
            let _ = window.hide();
        }
    }
}

#[tauri::command]
pub fn set_overlay_height(window: WebviewWindow, height: f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let logical = height.clamp(PILL_H, 320.0);
    let target_h = (logical * scale).round() as i32;
    let Ok(pos) = window.outer_position() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    if (size.height as i32 - target_h).unsigned_abs() <= 2 {
        return;
    }
    let new_y = grown_origin(pos.y, size.height as i32, target_h);
    ignore_saves_briefly();
    let _ = window.set_size(tauri::PhysicalSize::new(size.width, target_h as u32));
    let _ = window.set_position(PhysicalPosition::new(pos.x, new_y));
}

#[tauri::command]
pub fn save_overlay_position(window: WebviewWindow, x: i32, y: i32) {
    if saves_are_ignored() {
        return;
    }
    let Ok(monitors) = window.available_monitors() else {
        return;
    };
    let size = window.outer_size().unwrap_or(tauri::PhysicalSize::new(440, 140));
    let cx = x.saturating_add((size.width / 2) as i32);
    let cy = y.saturating_add((size.height / 2) as i32);
    let screens = screens_for(&monitors);
    let Some(screen) = screens
        .iter()
        .find(|screen| screen.contains_point(cx, cy))
    else {
        return;
    };
    let collapsed_h = collapsed_height(screen) as i32;
    let bottom = y.saturating_add(size.height as i32);
    let saved_y = bottom.saturating_sub(collapsed_h);
    let label = window.label().to_string();
    let screen_key = screen.key.clone();
    {
        let mut assignments = ASSIGNMENTS.lock().unwrap();
        note_drag(&mut assignments, &label, &screen_key);
    }
    let mut saved = SAVED.lock().unwrap();
    saved.insert(screen_key, (x, saved_y));
    store_saved(&saved);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        vec![
            Screen::new(0, 0, 1920, 1080, 2.0),
            Screen::new(-1512, 0, 1512, 982, 2.0),
        ]
    }

    fn window(label: &str, x: i32, y: i32) -> OverlayWindow {
        OverlayWindow {
            label: label.to_string(),
            x,
            y,
            width: 880,
            height: 280,
            measured: true,
        }
    }

    #[test]
    fn a_second_display_gets_its_own_pill() {
        let screens = screens();
        let windows = vec![window("mic-overlay", 400, 700)];
        let (ops, assignments) = plan_overlays(&screens, &windows, &[], &HashMap::new());
        assert!(assignments.iter().any(|a| a.screen_key == screens[0].key));
        assert!(assignments.iter().any(|a| a.screen_key == screens[1].key));
        assert!(ops.iter().any(|op| matches!(op, OverlayOp::Create { .. })));
    }

    #[test]
    fn anchor_on_a_display_to_the_left_stays_on_that_display() {
        let screen = Screen::new(-1512, 0, 1512, 982, 2.0);
        let (x, y) = anchor(&screen);
        assert!(x < 0, "x {x} should sit on the left display");
        assert!(screen.contains_point(x + 10, y + 10));
    }

    #[test]
    fn settled_pills_stay_put_and_a_stray_one_is_sent_back() {
        let screens = screens();
        let left = &screens[1];
        let windows = vec![
            window("mic-overlay", 400, 700),
            window("mic-overlay-2", 100, 400),
        ];
        let assignments = vec![
            Assignment {
                label: "mic-overlay".into(),
                screen_key: screens[0].key.clone(),
            },
            Assignment {
                label: "mic-overlay-2".into(),
                screen_key: left.key.clone(),
            },
        ];
        let (ops, _) = plan_overlays(&screens, &windows, &assignments, &HashMap::new());
        assert!(ops.iter().any(|op| matches!(op, OverlayOp::Keep { label } if label == "mic-overlay")));
        assert!(ops.iter().any(|op| matches!(
            op,
            OverlayOp::Place { label, x, .. } if label == "mic-overlay-2" && *x < 0
        )));
    }

    #[test]
    fn an_extra_pill_on_one_display_is_closed_when_every_display_is_covered() {
        let screen = Screen::new(0, 0, 1920, 1080, 1.0);
        let windows = vec![window("mic-overlay", 100, 100), window("mic-overlay-2", 200, 100)];
        let assignments = vec![Assignment {
            label: "mic-overlay".into(),
            screen_key: screen.key.clone(),
        }];
        let (ops, next) = plan_overlays(&[screen], &windows, &assignments, &HashMap::new());
        assert_eq!(next.len(), 1);
        assert!(ops.iter().any(|op| matches!(op, OverlayOp::Close { label } if label == "mic-overlay-2")));
    }

    #[test]
    fn a_saved_drag_is_reused_for_that_display() {
        let screen = Screen::new(0, 0, 1920, 1080, 1.0);
        let mut saved = HashMap::new();
        saved.insert(screen.key.clone(), (320, 640));
        let (x, y) = target_position(&screen, &saved);
        assert_eq!((x, y), (320, 640));
    }

    #[test]
    fn a_one_pixel_origin_change_keeps_the_same_screen_key() {
        let mut screen = Screen::new(0, 0, 1920, 1080, 2.0);
        let key = screen.key.clone();
        screen.x = 1;
        assert_eq!(screen.key, key);
        assert!(!key.contains(','));
        let mut saved = HashMap::new();
        saved.insert(key, (120, 240));
        assert_eq!(target_position(&screen, &saved), (120, 240));
    }

    #[test]
    fn a_drag_near_the_edge_is_not_sent_back_to_the_anchor() {
        let screen = Screen::new(0, 0, 1920, 1080, 1.0);
        let mut saved = HashMap::new();
        // The frame hangs off the right edge. Its left side is still on screen.
        saved.insert(screen.key.clone(), (1800, 800));
        assert_eq!(target_position(&screen, &saved), (1800, 800));
    }

    #[test]
    fn a_missed_first_move_is_retried_when_the_pill_is_still_collapsed() {
        let screen = Screen::new(0, 0, 1920, 1080, 2.0);
        let mut saved = HashMap::new();
        saved.insert(screen.key.clone(), (100, 200));
        let windows = vec![window("mic-overlay", 400, 700)];
        let assignments = vec![Assignment {
            label: "mic-overlay".into(),
            screen_key: screen.key.clone(),
        }];
        let (ops, _) = plan_overlays(&[screen], &windows, &assignments, &saved);
        assert!(ops.iter().any(|op| matches!(
            op,
            OverlayOp::Place { x: 100, y: 200, .. }
        )));
    }

    #[test]
    fn an_unmeasured_window_is_not_treated_as_homeless() {
        let screen = Screen::new(0, 0, 1920, 1080, 1.0);
        let mut lost = window("mic-overlay", 0, 0);
        lost.measured = false;
        let (ops, assignments) = plan_overlays(
            &[screen.clone()],
            &[lost],
            &[Assignment {
                label: "mic-overlay".into(),
                screen_key: screen.key.clone(),
            }],
            &HashMap::new(),
        );
        assert!(ops.iter().any(|op| matches!(op, OverlayOp::Keep { .. })));
        assert!(ops.iter().all(|op| !matches!(op, OverlayOp::Create { .. } | OverlayOp::Place { .. })));
        assert_eq!(assignments.len(), 1);
    }

    #[test]
    fn dragging_onto_another_display_swaps_the_assignment() {
        let screens = screens();
        let mut assignments = vec![
            Assignment {
                label: "mic-overlay".into(),
                screen_key: screens[0].key.clone(),
            },
            Assignment {
                label: "mic-overlay-2".into(),
                screen_key: screens[1].key.clone(),
            },
        ];
        note_drag(&mut assignments, "mic-overlay", &screens[1].key);
        assert_eq!(assignments[0].screen_key, screens[1].key);
        assert_eq!(assignments[1].screen_key, screens[0].key);
    }

    #[test]
    fn growing_the_sheet_keeps_the_bottom_edge() {
        let y = 400;
        let old_h = 280;
        let new_h = 640;
        let new_y = grown_origin(y, old_h, new_h);
        assert_eq!(new_y + new_h, y + old_h);
        assert!(new_y < y);
    }

    #[test]
    fn a_legacy_origin_key_is_copied_onto_the_stable_key() {
        let screen = Screen::new(10, 20, 1920, 1080, 2.0);
        let mut saved = HashMap::new();
        saved.insert("10,20,1920,1080".into(), (33, 44));
        adopt_legacy_positions(&[screen.clone()], &mut saved);
        assert_eq!(saved.get(&screen.key), Some(&(33, 44)));
    }
}
