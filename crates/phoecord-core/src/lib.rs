//! PhoeCord core: the shared value model and the Plugin API.
//!
//! Every other crate depends on this one and on nothing else of ours. It must stay small, free of
//! I/O (the exceptions: [`portable`] looks for `portable.txt` beside the executable, [`atomic`]
//! replaces a file) and stable: third-party plugins are built against the API defined in [`plugin`].

pub mod archived;
pub mod atomic;
pub mod channel_bookmarks;
pub mod client_link;
pub mod etf;
pub mod fonts;
pub mod message_facts;
pub mod modal;
pub mod overlay;
pub mod plugin;
pub mod plugin_data;
pub mod portable;
pub mod profile;
pub mod route;
pub mod stall;
mod val;
pub mod verbose;

pub use fonts::{FontFile, FontPack, FontUpdate};

pub use modal::{
    ButtonTone, CloseReason, MAX_IMAGE_SIDE, MAX_ROWS, MAX_TEXT, Modal, ModalButton, ModalError,
    ModalItem, ModalTile,
};
pub use plugin::{
    ChainHost, CommandOptionSpec, CommandSpec, Event, EventKind, FilePart, FrameScript, HidePart,
    Host, HostResponse, LOCAL_DELETE_EVENT, Layer, Manifest, MenuEntry, MenuKind, MenuWhen,
    MessageCommand, Plugin, SettingKind, SettingSpec, TIMER_EVENT, UiEvent, Verdict,
};
pub use val::Val;
