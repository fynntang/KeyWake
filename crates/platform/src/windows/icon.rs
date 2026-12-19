//! Per-plugin process grouping and per-window icons. Never change GPUI's shared class.
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Shell::SetCurrentProcessExplicitAppUserModelID,
        WindowsAndMessaging::*,
    },
};

pub fn plugin_app_id() {
    if let Ok(path) = std::env::current_exe() {
        // Stable across updates at the same path. Distinguish identically named binaries.
        let hash = path
            .to_string_lossy()
            .to_lowercase()
            .bytes()
            .fold(0xcbf29ce484222325u64, |v, b| {
                (v ^ b as u64).wrapping_mul(0x100000001b3)
            });
        let id: Vec<_> = format!("KeyWake.Plugin.P{hash:016X}")
            .encode_utf16()
            .chain([0])
            .collect();
        unsafe {
            SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
        }
    }
}

pub(crate) struct Owned(pub HICON);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.0);
        }
    }
}

fn create(png: &[u8], side: i32) -> Option<Owned> {
    if !(1..=1024).contains(&side) || png.is_empty() || png.len() > 1024 * 1024 {
        return None;
    }
    // Windows accepts the PNG resource of an ICO directly. No shared handles.
    let h = unsafe {
        CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x30000, side, side, 0)
    };
    if h.is_null() { None } else { Some(Owned(h)) }
}

// Load an owned, non-shared handle from the calling executable. Windows picks
// the closest frame in the group, including optically adjusted small artwork.
pub(crate) fn resource(id: u16, side: i32) -> Option<Owned> {
    let h = unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            id as usize as *const u16,
            IMAGE_ICON,
            side,
            side,
            0,
        )
    };
    if h.is_null() { None } else { Some(Owned(h)) }
}

enum Source {
    Png(Vec<u8>),
    Resource(u16),
}
const SLOTS: [(u32, SYSTEM_METRICS_INDEX); 2] = [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)];

pub struct WindowIcons {
    hwnd: HWND,
    source: Source,
    dpi: u32,
    owned: [Option<Owned>; 2],
}
impl WindowIcons {
    pub fn new(id: isize, source: Vec<u8>) -> Self {
        Self::install(id, Source::Png(source))
    }
    pub fn from_resource(id: isize, resource: u16) -> Self {
        Self::install(id, Source::Resource(resource))
    }
    fn install(id: isize, source: Source) -> Self {
        let mut icons = Self {
            hwnd: id as HWND,
            source,
            dpi: 0,
            owned: [None, None],
        };
        icons.refresh();
        icons
    }
    pub fn refresh(&mut self) {
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            if dpi == self.dpi || dpi == 0 {
                return;
            }
            for ((slot, metric), owned) in SLOTS.into_iter().zip(&mut self.owned) {
                let side = GetSystemMetricsForDpi(metric, dpi);
                let next = match &self.source {
                    Source::Png(bytes) => create(bytes, side),
                    Source::Resource(id) => resource(*id, side),
                };
                if let Some(h) = next {
                    SendMessageW(self.hwnd, WM_SETICON, slot as usize, h.0 as isize);
                    *owned = Some(h);
                }
            }
            self.dpi = dpi;
        }
    }
}
impl Drop for WindowIcons {
    fn drop(&mut self) {
        for ((slot, _), icon) in SLOTS.into_iter().zip(&self.owned) {
            if let Some(icon) = icon {
                unsafe {
                    if IsWindow(self.hwnd) != 0
                        && SendMessageW(self.hwnd, WM_GETICON, slot as usize, 0) == icon.0 as isize
                    {
                        SendMessageW(self.hwnd, WM_SETICON, slot as usize, 0);
                    }
                }
            }
        }
    }
}
