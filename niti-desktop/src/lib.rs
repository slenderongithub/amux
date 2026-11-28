//! niti's desktop app: a native GPUI client for niti-core. The UI lives in `ui`; everything it
//! shows comes from `core` (the engine process, its routes and events) folded by `state`.

pub mod core;
pub mod state;
pub mod ui;
