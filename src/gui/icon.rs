//! The program's icon in the window, the taskbar and the Dock: without it the window shows the logo of egui.
use eframe::egui::IconData;
use eframe::icon_data::from_png_bytes;

/// One drawing for the title bar, the taskbar and Alt+Tab, 16 to 64 pixels: few wide strokes stay clear there.
#[cfg(not(target_os = "macos"))]
const PNG: &[u8] = include_bytes!("../../assets/icon-mid.png");
/// macOS shows it in the Dock, much larger: the drawing with all the strokes.
#[cfg(target_os = "macos")]
const PNG: &[u8] = include_bytes!("../../assets/icon.png");

pub fn load() -> Result<IconData, Box<dyn std::error::Error + Send + Sync>> {
    Ok(from_png_bytes(PNG)?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_a_square_with_transparent_corners() {
        let icon = super::load().unwrap();
        assert_eq!((icon.width, icon.height), (512, 512));
        assert_eq!(icon.rgba[3], 0);
    }
}
