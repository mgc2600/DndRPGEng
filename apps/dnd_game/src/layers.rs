//! Draw order (z values). Bigger = drawn on top.
pub const GROUND: f32 = 0.0;
pub const DECOR: f32 = 1.0;
pub const OBJECTS: f32 = 2.0;
pub const ACTORS: f32 = 3.0;
pub const EFFECTS: f32 = 4.0;
/// Reserved: fog, darkness and light overlays go here.
#[allow(dead_code)]
pub const VISIBILITY: f32 = 8.0;
