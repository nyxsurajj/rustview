//! How everything looks, in one place: a darkroom. Greys without a tint, so that the colours of a photo are seen as they are, and one
//! orange, that of the logo, only for what is chosen. Sizes are pixels at 96 dpi, on a grid of four. Colours are 0xAARRGGBB.

/// Around the photo. early.rs draws the same without the graphics card.
pub const CANVAS: u32 = 0xFF14_1414;
/// What floats over the photo.
pub const SHEET: u32 = 0xFF1C_1C1C;
/// Under the strip, and in fields.
pub const FILM: u32 = 0xFF0E_0E0E;
/// Under the mouse, or open; held down.
pub const RAISED: u32 = 0xFF2B_2B2B;
pub const HELD: u32 = 0xFF36_3636;
/// The edge of a sheet, and between two groups.
pub const LINE: u32 = 0x17FF_FFFF;
/// Text: what is read first, what goes with it, and what is only there when it is looked for.
pub const INK: u32 = 0xFFED_EDED;
pub const INK2: u32 = 0xFFA8_A8A8;
pub const INK3: u32 = 0xFF8A_8A8A;
/// Cannot be used now.
pub const OFF: u32 = 0xFF5C_5C5C;
pub const ACCENT: u32 = 0xFFE8_622F;
pub const ACCENT_UP: u32 = 0xFFF0_7443;
pub const ACCENT_DOWN: u32 = 0xFFD9_562A;
/// Text on the accent: dark, white could hardly be read there.
pub const ON_ACCENT: u32 = 0xFF14_1414;
/// Close, as everywhere in Windows.
pub const SHUT: u32 = 0xFFC4_2B1C;
/// The way of a slider that is not gone yet.
pub const REST: u32 = 0xFF4A_4A4A;
/// Over what is cut off, and over everything while a question is open.
pub const SHADE: u32 = 0x9E0C_0C0C;
pub const DIMMED: u32 = 0x8C00_0000;

/// Three sizes of text, and two of icons.
pub const SMALL: f64 = 12.0;
pub const TEXT: f64 = 13.0;
pub const HEAD: f64 = 16.0;
pub const ICON: f64 = 18.0;
pub const TINY: f64 = 12.0;

/// Roundness. What lies in a sheet is rounder by as much less as it is away from its edge.
pub const ROUND: f64 = 16.0;
pub const LIST: f64 = 12.0;
pub const BAR: f64 = 10.0;
pub const BUTTON: f64 = 8.0;
pub const FRAME: f64 = 3.0;
