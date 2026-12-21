//! The TrueType reader and rasteriser live in the kernel (text features use the same
//! glyph outlines); the drawings use them from there.

pub use ploceus_kernel::font::*;
