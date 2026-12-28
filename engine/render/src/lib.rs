//! Frost Render: draws the world with wgpu. Knows nothing about the network or the window system.

mod arena;
mod atlas;
mod gpu;
pub mod mesh;
mod overlay;
pub mod scene;
mod shaded;
mod terrain;
mod timer;

pub use atlas::{Atlas, Rect};
pub use gpu::{Renderer, Sky, View};
pub use mesh::Look;
pub use overlay::Overlay;
pub use scene::{BRIGHT, Batch, CLOUD, GLINT, NO_FOG, PORTAL, Point, Scene, WEATHER};
pub use shaded::{Moment, Shading, macros};
pub use terrain::{Stats, Terrain};
