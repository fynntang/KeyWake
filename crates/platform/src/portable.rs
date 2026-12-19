//! Without native ownership, the plugin draws the host's shared controls.
pub const NATIVE_DOCK: bool = false;
pub const CAN_PIN: bool = false;

// Let the native window manager handle the frame. Draw an opaque background.
pub fn round_window(_: isize) {}

pub fn frost(_: isize) -> bool {
    false
}

pub fn is_pinned(_: isize) -> bool {
    false
}

pub fn pin(_: isize, _: bool) -> bool {
    false
}
