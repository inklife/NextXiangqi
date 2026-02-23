use serde::{Deserialize, Serialize};

/// Screenshot capture mode
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptureMode {
    /// Background capture (window can be occluded)
    Background,
    /// Foreground capture (direct screen capture)
    Foreground,
}

/// Information about a window
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    /// Platform-specific window handle (HWND on Windows)
    pub hwnd: u64,
    /// Window title
    pub title: String,
    /// Window class name
    pub class_name: String,
    /// Window position and size
    pub rect: WindowRect,
}

/// Window rectangle
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Captured image data
#[derive(Debug, Clone)]
pub struct CapturedImage {
    pub width: u32,
    pub height: u32,
    /// RGBA pixel data
    pub data: Vec<u8>,
}

impl CapturedImage {
    /// Convert to an `image::RgbaImage`
    pub fn to_rgba_image(&self) -> image::RgbaImage {
        image::RgbaImage::from_raw(self.width, self.height, self.data.clone())
            .expect("Failed to create RgbaImage from capture data")
    }

    /// Convert to an `image::RgbImage`
    pub fn to_rgb_image(&self) -> image::RgbImage {
        let rgba = self.to_rgba_image();
        image::DynamicImage::ImageRgba8(rgba).to_rgb8()
    }

    /// Save to PNG file (for debugging)
    pub fn save_png(&self, path: &str) -> anyhow::Result<()> {
        let img = self.to_rgba_image();
        img.save(path)?;
        Ok(())
    }
}
