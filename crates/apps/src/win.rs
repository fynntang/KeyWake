use super::{Application, record};
use std::{collections::HashSet, path::Path};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::*,
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::{HSTRING, Interface, PWSTR},
};

// A process-local copy of a Shell-issued absolute item ID list. No COM interface
// crosses apartments and no PIDL ever comes from disk or a search query.
#[derive(Clone)]
pub struct Target(Vec<u8>);

struct Com(bool);
impl Com {
    fn init() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}
fn string(value: PWSTR) -> Option<String> {
    unsafe {
        let s = value.to_string().ok();
        CoTaskMemFree(Some(value.0.cast()));
        s
    }
}
fn entry(item: &IShellItem, source: &str) -> Option<(Application, Target)> {
    unsafe {
        let name = string(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?;
        let key = string(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?)?;
        if name.trim().is_empty() || key.is_empty() {
            return None;
        }
        let pidl = SHGetIDListFromObject(item).ok()?;
        let size = ILGetSize(Some(pidl)) as usize;
        let bytes = std::slice::from_raw_parts(pidl.cast::<u8>(), size).to_vec();
        CoTaskMemFree(Some(pidl.cast()));
        if size < 2 {
            return None;
        }
        Some((
            record(name, source.to_string(), &key.to_lowercase()),
            Target(bytes),
        ))
    }
}

fn apps(out: &mut Vec<(Application, Target)>) -> windows::core::Result<()> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            items.Next(&mut next, None)?;
            let Some(item) = next[0].take() else { break };
            if let Some(value) = entry(&item, "Windows") {
                out.push(value)
            }
        }
        Ok(())
    }
}

fn menu(path: &Path, depth: usize, names: &HashSet<String>, out: &mut Vec<(Application, Target)>) {
    use std::os::windows::fs::MetadataExt;
    if depth > 8 || path.to_string_lossy().starts_with(r"\\") {
        return;
    }
    let Ok(dir) = path.read_dir() else { return };
    for file in dir.flatten() {
        let Ok(meta) = file.metadata() else { continue };
        if meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
            continue;
        }
        let path = file.path();
        if meta.is_dir() {
            menu(&path, depth + 1, names, out);
            continue;
        }
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        {
            continue;
        }
        if path
            .file_stem()
            .is_some_and(|s| names.contains(&s.to_string_lossy().to_lowercase()))
        {
            continue;
        }
        let item: windows::core::Result<IShellItem> =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None) };
        if let Ok(item) = item
            && let Some(value) = entry(&item, "Start")
            && !names.contains(&value.0.name.to_lowercase())
        {
            out.push(value)
        }
    }
}

// Include redirected Programs folders when outside Start Menu, but don't
// subscribe to redirected network shares or traverse junctions.
pub(super) fn menu_roots() -> Vec<std::path::PathBuf> {
    use keywake_location_platform::System;
    use keywake_locations::{Kind, Provider};
    let _com = Com::init();
    let mut roots = vec![];
    for id in [
        FOLDERID_StartMenu,
        FOLDERID_CommonStartMenu,
        FOLDERID_Programs,
        FOLDERID_CommonPrograms,
    ] {
        if let Ok(p) = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None) }
            && let Some(path) = string(p).map(std::path::PathBuf::from)
            && path.parent().is_some()
            && !roots.iter().any(|root| path.starts_with(root))
            && System.inspect(&path) == Kind::Folder
        {
            roots.push(path);
        }
    }
    roots
}

pub fn collect() -> Vec<(Application, Target)> {
    let _com = Com::init();
    let mut out = vec![];
    let _ = apps(&mut out);
    let names = out.iter().map(|v| v.0.name.to_lowercase()).collect();
    for id in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
        if let Ok(p) = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None) }
            && let Some(path) = string(p)
        {
            menu(Path::new(&path), 0, &names, &mut out);
        }
    }
    out
}

pub fn launch(target: &Target) -> bool {
    let _com = Com::init();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_FLAG_NO_UI,
        lpIDList: target.0.as_ptr().cast_mut().cast(),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info).is_ok() }
}

pub fn icon(target: &Target) -> Option<Vec<u8>> {
    let _com = Com::init();
    unsafe {
        let item: IShellItem = SHCreateItemFromIDList(target.0.as_ptr().cast()).ok()?;
        let factory = item.cast::<IShellItemImageFactory>().ok()?;
        let bitmap = factory
            .GetImage(
                SIZE { cx: 256, cy: 256 },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        let result = png(bitmap);
        let _ = DeleteObject(bitmap.into());
        result
    }
}
fn png(bitmap: HBITMAP) -> Option<Vec<u8>> {
    let mut obj = BITMAP::default();
    if unsafe {
        GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&mut obj as *mut BITMAP).cast()),
        )
    } == 0
    {
        return None;
    }
    let (w, h) = (obj.bmWidth, obj.bmHeight);
    if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if rows != h {
            return None;
        }
    }
    let opaque = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2);
        if opaque {
            p[3] = 255
        }
        let alpha = u16::from(p[3]);
        if (1..255).contains(&alpha) {
            for c in &mut p[..3] {
                *c = (u16::from(*c) * 255 / alpha).min(255) as u8
            }
        }
    }
    let img = image::RgbaImage::from_raw(w as u32, h as u32, pixels)?;
    let img = image::DynamicImage::ImageRgba8(img).resize(
        256,
        256,
        image::imageops::FilterType::Triangle,
    );
    let mut square = image::RgbaImage::new(256, 256);
    image::imageops::overlay(
        &mut square,
        &img,
        ((256 - img.width()) / 2).into(),
        ((256 - img.height()) / 2).into(),
    );
    let mut bytes = std::io::Cursor::new(vec![]);
    square.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
    Some(bytes.into_inner())
}
