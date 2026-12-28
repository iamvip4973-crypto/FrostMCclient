//! Frost Shaders: shader packs as text. Written from the public documentation of the format (OptiFine's `shaders.txt` and
//! shaders.properties), not from the code of a mod. `frost-render` draws with what comes out of here.

mod directives;
mod expression;
mod pack;
mod preprocess;
mod properties;
mod screens;

pub use directives::{Directives, evaluate};
pub use expression::{Expression, Memory, Value};
pub use pack::{Choice, ShaderPack};
pub use preprocess::{Macros, resolve};
pub use properties::{Named, Properties, numbered};
pub use screens::Entry;
