use super::*;
use object::{
    Architecture, BinaryFormat, Object, ObjectKind, ObjectSegment,
    read::{ReadCache, ReadRef},
};
use std::ops::Range;

const PLATFORM: &str = "market_platform";

// The reader fetches tables at their file offsets, not the contents of every
// section. Bound requests before allocating for untrusted table lengths.
#[derive(Clone, Copy)]
struct Headers<'a>(&'a ReadCache<fs::File>);

impl<'a> ReadRef<'a> for Headers<'a> {
    fn len(self) -> Result<u64, ()> {
        self.0.len()
    }

    fn read_bytes_at(self, offset: u64, size: u64) -> Result<&'a [u8], ()> {
        if size > 32 * 1024 * 1024 {
            return Err(());
        }
        self.0.read_bytes_at(offset, size)
    }

    fn read_bytes_at_until(self, range: Range<u64>, delimiter: u8) -> Result<&'a [u8], ()> {
        self.0.read_bytes_at_until(range, delimiter)
    }
}

// Check the package target without invoking the system loader. This does not
// establish publisher trust or guarantee that all DLLs will be present.
pub(super) fn check(path: &Path) -> Check {
    inspect(path).map_err(|_| BINARY)?;
    #[cfg(unix)]
    {
        // Permission changes belong only to the unpublished staging directory.
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|_| WRITE)?;
    }
    Ok(())
}

pub(crate) fn inspect(path: &Path) -> Check {
    let input = fs::File::open(path).map_err(|_| BINARY)?;
    let size = input.metadata().map_err(|_| BINARY)?.len();
    let cache = ReadCache::new(input);
    let file = object::File::parse(Headers(&cache)).map_err(|_| BINARY)?;
    let format = if cfg!(windows) {
        BinaryFormat::Pe
    } else if cfg!(target_os = "macos") {
        BinaryFormat::MachO
    } else {
        BinaryFormat::Elf
    };
    let cpu = match std::env::consts::ARCH {
        "x86_64" => Architecture::X86_64,
        "x86" => Architecture::I386,
        "aarch64" => Architecture::Aarch64,
        "arm" => Architecture::Arm,
        "riscv64" => Architecture::Riscv64,
        _ => return Err(PLATFORM),
    };
    if file.format() != format
        || file.architecture() != cpu
        || file.is_64() != cfg!(target_pointer_width = "64")
        || file.is_little_endian() != cfg!(target_endian = "little")
    {
        return Err(PLATFORM);
    }
    if !is_program(&file) || file.entry() <= file.relative_address_base() {
        return Err(BINARY);
    }
    let mut has_entry = false;
    for segment in file.segments() {
        let (offset, len) = segment.file_range();
        if offset.checked_add(len).is_none_or(|end| end > size) {
            return Err(BINARY);
        }
        // Mach-O LC_MAIN uses a file offset. PE and ELF use a virtual address.
        let start = if cfg!(target_os = "macos") {
            offset
        } else {
            segment.address()
        };
        if segment.permissions().executable()
            && file
                .entry()
                .checked_sub(start)
                .is_some_and(|delta| delta < len.min(segment.size()))
        {
            has_entry = true;
        }
    }
    if !has_entry {
        return Err(BINARY);
    }
    Ok(())
}

#[cfg(windows)]
fn is_program<'a>(file: &object::File<'a, Headers<'a>>) -> bool {
    use object::{
        pe,
        read::pe::{ImageNtHeaders, ImageOptionalHeader},
    };
    let subsystem = match file {
        object::File::Pe32(pe) => pe.nt_headers().optional_header().subsystem(),
        object::File::Pe64(pe) => pe.nt_headers().optional_header().subsystem(),
        _ => return false,
    };
    file.kind() == ObjectKind::Executable
        && matches!(
            subsystem,
            pe::IMAGE_SUBSYSTEM_WINDOWS_GUI | pe::IMAGE_SUBSYSTEM_WINDOWS_CUI
        )
        && matches!(file.flags(), object::FileFlags::Coff { characteristics }
            if characteristics.contains(pe::IMAGE_FILE_EXECUTABLE_IMAGE))
}

#[cfg(target_os = "macos")]
fn is_program<'a>(file: &object::File<'a, Headers<'a>>) -> bool {
    file.format() == object::BinaryFormat::MachO && file.kind() == ObjectKind::Executable
}

#[cfg(not(any(windows, target_os = "macos")))]
fn is_program<'a>(file: &object::File<'a, Headers<'a>>) -> bool {
    // Linux PIE executables report ET_DYN. A shared library without an
    // executable entry point will fail the segment check above.
    file.format() == object::BinaryFormat::Elf
        && matches!(file.kind(), ObjectKind::Executable | ObjectKind::Dynamic)
}

#[cfg(windows)]
pub(super) fn publish(source: &Path, dest: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (src, dst) = (wide(source), wide(dest));
    // Both paths descend from the same canonical root. MoveFileW rejects
    // existing destinations, including empty directories.
    if unsafe { MoveFileW(src.as_ptr(), dst.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "android"))]
pub(super) fn publish(source: &Path, dest: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        source,
        CWD,
        dest,
        RenameFlags::NOREPLACE,
    )?)
}

#[cfg(not(any(
    windows,
    target_os = "macos",
    target_os = "linux",
    target_os = "android"
)))]
pub(super) fn publish(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
