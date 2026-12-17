//! Performance Bar overlay geometry and the persisted corner choice.
//!
//! Geometry is pure (physical pixels in, physical pixels out) so DPI and
//! multi-monitor placement can be unit-tested without a window.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Logical window size. The frontend bar is narrower when some metrics are
/// unavailable; this is the maximum transparent window that holds it.
pub const OVERLAY_WIDTH: f64 = 680.0;
pub const OVERLAY_HEIGHT: f64 = 34.0;
pub const OVERLAY_MARGIN: f64 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayPosition {
  #[default]
  TopRight,
  TopLeft,
  TopCenter,
  BottomRight,
  BottomLeft,
}

impl OverlayPosition {
  pub fn as_str(self) -> &'static str {
    match self {
      Self::TopRight => "topRight",
      Self::TopLeft => "topLeft",
      Self::TopCenter => "topCenter",
      Self::BottomRight => "bottomRight",
      Self::BottomLeft => "bottomLeft",
    }
  }

  /// Unknown/old values fall back to the default instead of failing the whole
  /// settings file.
  pub fn parse(value: &str) -> Self {
    match value {
      "topLeft" | "top-left" => Self::TopLeft,
      "topCenter" | "top-center" => Self::TopCenter,
      "bottomRight" | "bottom-right" => Self::BottomRight,
      "bottomLeft" | "bottom-left" => Self::BottomLeft,
      _ => Self::TopRight,
    }
  }

  pub fn is_top(self) -> bool {
    matches!(self, Self::TopLeft | Self::TopRight | Self::TopCenter)
  }

  pub fn is_left(self) -> bool {
    matches!(self, Self::TopLeft | Self::BottomLeft)
  }
}

impl Serialize for OverlayPosition {
  fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(self.as_str())
  }
}

impl<'de> Deserialize<'de> for OverlayPosition {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    let value = String::deserialize(deserializer)?;
    Ok(Self::parse(&value))
  }
}

/// Physical-pixel rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
  pub x: i32,
  pub y: i32,
  pub width: u32,
  pub height: u32,
}

/// Physical rect for the overlay window on the given monitor.
pub fn overlay_rect(position: OverlayPosition, monitor: ScreenRect, scale: f64) -> ScreenRect {
  let scale = if scale.is_finite() && scale > 0.0 {
    scale
  } else {
    1.0
  };
  let width = (OVERLAY_WIDTH * scale).round().max(1.0) as i32;
  let height = (OVERLAY_HEIGHT * scale).round().max(1.0) as i32;
  let margin = (OVERLAY_MARGIN * scale).round() as i32;

  let left = monitor.x;
  let top = monitor.y;
  let right = left + monitor.width as i32;
  let bottom = top + monitor.height as i32;

  let x = match position {
    OverlayPosition::TopLeft => left + margin,
    OverlayPosition::TopCenter => left + (monitor.width as i32 - width) / 2,
    OverlayPosition::TopRight => right - width - margin,
    OverlayPosition::BottomLeft => left + margin,
    OverlayPosition::BottomRight => right - width - margin,
  };
  let y = if position.is_top() {
    top + margin
  } else {
    bottom - height - margin
  };

  ScreenRect {
    x,
    y,
    width: width as u32,
    height: height as u32,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn monitor() -> ScreenRect {
    ScreenRect {
      x: 1920,
      y: -200,
      width: 2560,
      height: 1440,
    }
  }

  #[test]
  fn top_right_uses_the_monitor_bounds_and_margin() {
    let rect = overlay_rect(OverlayPosition::TopRight, monitor(), 1.0);
    assert_eq!(rect.width, 680);
    assert_eq!(rect.height, 34);
    assert_eq!(rect.x, 1920 + 2560 - 680 - 14);
    assert_eq!(rect.y, -200 + 14);
  }

  #[test]
  fn all_four_corners_are_supported() {
    let top_left = overlay_rect(OverlayPosition::TopLeft, monitor(), 1.0);
    assert_eq!(top_left.x, 1920 + 14);
    assert_eq!(top_left.y, -200 + 14);

    let bottom_right = overlay_rect(OverlayPosition::BottomRight, monitor(), 1.0);
    assert_eq!(bottom_right.x, 1920 + 2560 - 680 - 14);
    assert_eq!(bottom_right.y, -200 + 1440 - 34 - 14);

    let bottom_left = overlay_rect(OverlayPosition::BottomLeft, monitor(), 1.0);
    assert_eq!(bottom_left.x, 1920 + 14);
    assert_eq!(bottom_left.y, -200 + 1440 - 34 - 14);
  }

  #[test]
  fn dpi_scale_applies_to_size_and_margin() {
    let rect = overlay_rect(OverlayPosition::TopRight, monitor(), 1.5);
    assert_eq!(rect.width, 1020);
    assert_eq!(rect.height, 51);
    assert_eq!(rect.x, 1920 + 2560 - 1020 - 21);
    assert_eq!(rect.y, -200 + 21);
  }

  #[test]
  fn invalid_scale_falls_back_to_one() {
    assert_eq!(
      overlay_rect(OverlayPosition::TopRight, monitor(), 0.0),
      overlay_rect(OverlayPosition::TopRight, monitor(), 1.0)
    );
  }

  #[test]
  fn position_serializes_as_camel_case_and_tolerates_unknown_values() {
    assert_eq!(OverlayPosition::BottomLeft.as_str(), "bottomLeft");
    assert_eq!(OverlayPosition::parse("bottom-left"), OverlayPosition::BottomLeft);
    assert_eq!(OverlayPosition::parse("nonsense"), OverlayPosition::TopRight);
    assert_eq!(
      serde_json::to_string(&OverlayPosition::TopLeft).unwrap(),
      "\"topLeft\""
    );
    let parsed: OverlayPosition = serde_json::from_str("\"sideways\"").unwrap();
    assert_eq!(parsed, OverlayPosition::TopRight);
  }

  #[test]
  fn top_center_horizontally_centers_on_monitor() {
    let rect = overlay_rect(OverlayPosition::TopCenter, monitor(), 1.0);
    // monitor: x=1920, y=-200, width=2560, height=1440
    // overlay: width=680, height=34, margin=14
    // x should be 1920 + (2560 - 680) / 2 = 1920 + 940 = 2860
    assert_eq!(rect.x, 2860);
    // y should be -200 + 14 = -186
    assert_eq!(rect.y, -186);
    assert_eq!(rect.width, 680);
    assert_eq!(rect.height, 34);
  }

  #[test]
  fn top_center_dpi_scale_applies() {
    let rect = overlay_rect(OverlayPosition::TopCenter, monitor(), 1.5);
    // overlay: width=680*1.5=1020 rounded, height=34*1.5=51 rounded, margin=14*1.5=21 rounded
    assert_eq!(rect.width, 1020);
    assert_eq!(rect.height, 51);
    // x = 1920 + (2560 - 1020) / 2 = 1920 + 770 = 2690
    assert_eq!(rect.x, 2690);
    // y = -200 + 21 = -179
    assert_eq!(rect.y, -179);
  }

  #[test]
  fn top_center_invalid_scale_falls_back_to_one() {
    assert_eq!(
      overlay_rect(OverlayPosition::TopCenter, monitor(), 0.0),
      overlay_rect(OverlayPosition::TopCenter, monitor(), 1.0)
    );
  }

  #[test]
  fn top_center_is_top() {
    assert!(OverlayPosition::TopCenter.is_top());
  }

  #[test]
  fn top_center_is_not_left() {
    assert!(!OverlayPosition::TopCenter.is_left());
  }
}
