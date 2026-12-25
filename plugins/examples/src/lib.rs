//! The code shown in `docs/PLUGIN_TUTORIAL.md` and `docs/PLUGIN_RECIPES.md`. Each file is a
//! whole small plugin, built and tested with the rest, so what the guides show is code that
//! works. `tests/docs.rs` checks the guides against these files.
//!
//! Built as a plugin, this crate is the one the tutorial ends with.
use lounge_plugin_sdk as sdk;

pub mod recipes {
    pub mod assets;
    pub mod channels;
    pub mod continue_watching;
    pub mod open_app;
    pub mod own_types;
    pub mod pieces;
    pub mod play_stream;
    pub mod resolve;
    pub mod rows;
    pub mod search;
    pub mod server;
    pub mod settings;
    pub mod sheet;
    pub mod sign_in;
    pub mod testing;
    pub mod told;
    pub mod wallpaper;
}

pub mod tutorial {
    pub mod gallery;
    pub mod fetch;
    pub mod setting;
    pub mod tiles;
}

sdk::export_plugin!(tutorial::gallery::Mine);
