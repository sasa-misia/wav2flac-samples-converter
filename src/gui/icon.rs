//! The program's icon in the window, the taskbar, the Dock and on the page: without it the window shows the logo of
//! egui.
use eframe::egui::IconData;
use eframe::icon_data::from_png_bytes;

type Loaded = Result<IconData, Box<dyn std::error::Error + Send + Sync>>;

/// For 32 to 64 pixels: few wide strokes stay clear there.
pub fn small() -> Loaded {
    Ok(from_png_bytes(include_bytes!("../../assets/icon-mid.png"))?)
}

/// For 96 pixels and more: the drawing with all the strokes.
pub fn large() -> Loaded {
    Ok(from_png_bytes(include_bytes!("../../assets/icon.png"))?)
}

/// macOS shows it in the Dock, much larger than a title bar or a taskbar.
pub fn window() -> Loaded {
    if cfg!(target_os = "macos") { large() } else { small() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icons_are_squares_with_transparent_corners() {
        for icon in [super::small().unwrap(), super::large().unwrap()] {
            assert_eq!((icon.width, icon.height), (512, 512));
            assert_eq!(icon.rgba[3], 0);
        }
    }
}
