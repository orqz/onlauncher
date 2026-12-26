//! Our look and choice of numbers, written as settings for MangoHud.
use crate::model::*;
use std::path::Path;

const TEXT: &str = "FFFFFF";
const LABEL: &str = "C4C4C4";
const DIVIDER: &str = "8A8A8A";
const SHADOW: &str = "000000";
const BAD: &str = "F68774";

/// Below this many frames per second the number turns red.
const SLOW: u32 = 30;
/// From this load on, the processor is what holds the game back.
const CPU_FULL: u32 = 95;

/// The combination that hides and shows the overlay in a game.
pub const HOTKEY: &str = "Right Shift + F12";

pub fn settings(overlay: &Overlay, font: Option<&Path>) -> String {
    let size = overlay.size.clamp(10, 96);
    let mut lines = vec![
        "# Written by onlauncher. Changes made here are lost.".to_owned(),
        // The order below is the order on screen.
        "legacy_layout=0".into(),
        format!("position={}", position(overlay.corner)),
        format!("font_size={size}"),
        format!("font_size_secondary={size}"),
        "hide_fps_superscript=1".into(),
        "background_alpha=0".into(),
        "text_outline=1".into(),
        "text_outline_thickness=1".into(),
        format!("text_outline_color={SHADOW}"),
        format!("text_color={TEXT}"),
        format!("horizontal_separator_color={DIVIDER}"),
        "toggle_hud=Shift_R+F12".into(),
    ];
    lines.extend(["gpu", "cpu", "vram", "ram", "engine"].map(|part| format!("{part}_color={LABEL}")));
    // The rest of MangoHud's keys would limit the frame rate or write logs by accident.
    let keys = ["hud_position", "logging", "fps_limit", "preset"].map(|key| format!("toggle_{key}="));
    lines.extend(keys);
    lines.extend(
        ["reload_cfg=", "upload_log=", "upload_logs=", "reset_fps_metrics=", "frame_timing=0"].map(String::from),
    );
    if !overlay.on {
        lines.push("no_display=1".into());
    }
    // MangoHud can't line a single row up with the right edge, so a table goes there.
    let right = matches!(overlay.corner, Corner::TopRight | Corner::BottomRight);
    if !overlay.detailed && !right {
        lines.extend(["horizontal=1".into(), "hud_compact=1".into()]);
    }
    lines.extend(numbers(overlay));
    lines.join("\n") + "\n" + &font.map(|font| format!("font_file={}\n", font.display())).unwrap_or_default()
}

fn numbers(overlay: &Overlay) -> Vec<String> {
    let mut lines = Vec::new();
    // Even naming a number to turn it off would leave a gap for it.
    let mut add = |shown: bool, settings: &[&str]| {
        lines.extend(settings.iter().filter(|_| shown).map(|line| line.to_string()));
    };
    let slow = format!("fps_value={SLOW},{}", SLOW + 1);
    let slow_colors = format!("fps_color={BAD},{BAD},{TEXT}");
    add(overlay.fps, &["fps=1", "fps_text=FPS", "fps_color_change=1", &slow, &slow_colors]);
    add(!overlay.frame_time, &["frametime=0"]);
    add(overlay.low, &["fps_metrics=0.01"]);
    let full = format!("cpu_load_value={CPU_FULL},{}", CPU_FULL + 1);
    let full_colors = format!("cpu_load_color={TEXT},{TEXT},{BAD}");
    add(overlay.cpu, &["cpu_stats=1", "cpu_temp=1", "cpu_load_change=1", &full, &full_colors]);
    add(overlay.gpu, &["gpu_stats=1", "gpu_temp=1"]);
    add(overlay.ram, &["ram=1"]);
    add(overlay.video_memory, &["vram=1"]);
    add(overlay.session, &["duration=1"]);
    add(overlay.clock, &["time=1", "time_no_label=1", "time_format=%H:%M"]);
    lines
}

fn position(corner: Corner) -> &'static str {
    match corner {
        Corner::TopLeft => "top-left",
        Corner::TopRight => "top-right",
        Corner::BottomLeft => "bottom-left",
        Corner::BottomRight => "bottom-right",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_only_what_was_chosen() {
        let on = Overlay { on: true, ..Overlay::default() };
        let all = settings(&on, None);
        for line in ["fps=1", "fps_metrics=0.01", "vram=1", "horizontal=1", "position=top-left"] {
            assert!(all.lines().any(|l| l == line), "{line}");
        }
        assert!(!all.contains("no_display"));
        let few = Overlay { cpu: false, clock: false, corner: Corner::BottomRight, ..on };
        let few = settings(&few, Some(Path::new("/f.ttf")));
        for line in ["position=bottom-right", "font_file=/f.ttf"] {
            assert!(few.lines().any(|l| l == line), "{line}");
        }
        assert!(!["cpu_stats", "time_format", "horizontal=1"].iter().any(|name| few.contains(name)));
        assert!(settings(&Overlay::default(), None).contains("no_display=1"));
    }
}
