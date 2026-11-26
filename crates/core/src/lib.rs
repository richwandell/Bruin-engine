//! Platform independent engine logic. Nothing in this crate touches the browser,
//! so all of it can be unit tested natively with `cargo test`.

pub mod animation;
pub mod arena;
pub mod bvh;
pub mod camera;
pub mod character;
pub mod color;
pub mod culling;
pub mod environment;
pub mod geometry;
pub mod ik;
pub mod material;
pub mod model;
pub mod physics;
pub mod raycast;
pub mod render_list;
pub mod scene;
pub mod skin;
pub mod tracing;
pub mod water;

pub use glam;
