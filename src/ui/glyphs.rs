//! Line glyphs from the Monitor mockup (24 × 24 viewBox), drawn with
//! `minice_glass::glyph`.

pub const LAYERS: &str = "M12 3.5l8.5 4.25L12 12 3.5 7.75zM3.5 12L12 16.25 20.5 12M3.5 16.25L12 20.5l8.5-4.25";
pub const BOLT: &str = "M13.5 2.75L5.75 13.25h6l-1.25 8 7.75-10.5h-6z";
pub const CPU: &str = "M8.5 5.5h7a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3h-7a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3zM10.5 9.5h3a1 1 0 0 1 1 1v3a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1v-3a1 1 0 0 1 1-1zM9.5 2.5v3M14.5 2.5v3M9.5 18.5v3M14.5 18.5v3M2.5 9.5h3M2.5 14.5h3M18.5 9.5h3M18.5 14.5h3";
pub const TERM: &str = "M7 4h10a4 4 0 0 1 4 4v8a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V8a4 4 0 0 1 4-4zM7.5 9.5l2.5 2.5-2.5 2.5M12.5 15h4";
pub const GEAR: &str = "M12 9a3 3 0 1 0 .01 0zM19.4 13.5l1.6 1.2-2 3.4-1.9-.7a7 7 0 0 1-2 1.2L14.8 21h-4l-.3-2.4a7 7 0 0 1-2-1.2l-1.9.7-2-3.4 1.6-1.2a7 7 0 0 1 0-2.4L4.6 9.9l2-3.4 1.9.7a7 7 0 0 1 2-1.2L10.8 3.6h4l.3 2.4a7 7 0 0 1 2 1.2l1.9-.7 2 3.4-1.6 1.2a7 7 0 0 1 0 2.4z";
pub const END: &str = "M12 3a9 9 0 1 0 .01 0zM8.5 8.5l7 7M15.5 8.5l-7 7";
pub const CHEVRON_RIGHT: &str = "M9.5 6l6 6-6 6";
pub const CHEVRON_DOWN: &str = "M6 9.5l6 6 6-6";
pub const SORT_DOWN: &str = "M6 9.5l6 6 6-6";
pub const SORT_UP: &str = "M6 14.5l6-6 6 6";
pub const SEARCH: &str = "M11 4a7 7 0 1 1 0 14a7 7 0 1 1 0-14zM20.5 20.5L16 16";
/// Priority: three rising bars.
pub const PRIORITY: &str = "M6 18.5v-4M12 18.5v-8M18 18.5V5.5";
/// Restart: a circular arrow.
pub const RESTART: &str = "M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4.5v4h-4";
/// Memory: a RAM stick with its contacts.
pub const MEMORY: &str = "M3.5 7.5h17v8h-17zM7 15.5v3M10.5 15.5v3M14 15.5v3M17.5 15.5v3M7.5 10.5v2M12 10.5v2M16.5 10.5v2";
/// A fan: hub and four swept blades (menu lines; the Fans card draws its own picture).
pub const FAN: &str = "M12 10a2 2 0 1 0 .01 0zM12 10c0-3 1-6 4-6M14 12c3 0 6 1 6 4M12 14c0 3-1 6-4 6M10 12c-3 0-6-1-6-4";
/// A water drop: the pump.
pub const DROP: &str = "M12 3.5c2.5 3.6 5.5 6.6 5.5 10a5.5 5.5 0 0 1-11 0c0-3.4 3-6.4 5.5-10z";
