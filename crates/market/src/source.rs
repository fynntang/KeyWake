//! Official packages can be local ZIPs or reviewed HTTPS URLs.
mod local;
mod remote;
pub(crate) use remote::public_agent;
#[cfg(test)]
mod tests;

use std::path::Path;

const ADDRESS: &str = "market_address";
const PATH: &str = "market_path";
const READ: &str = "market_read";
const LIMIT: &str = "market_limits";

pub(super) fn https(input: &str) -> bool {
    input
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
}

pub fn web_url(input: &str) -> Result<String, &'static str> {
    Ok(remote::url(input.trim())?.into())
}

pub fn resolve(index: &str, package: &str) -> Result<String, &'static str> {
    if https(package) {
        return web_url(package);
    }
    let relative = package.strip_prefix("./").unwrap_or(package);
    if relative.contains(['\\', ':', '#', '?', '%'])
        || relative
            .split('/')
            .any(|part| matches!(part, "" | "." | ".."))
        || relative.chars().any(char::is_control)
    {
        return Err(PATH);
    }
    let index = Path::new(index);
    if !index.is_absolute() || !relative.to_ascii_lowercase().ends_with(".zip") {
        return Err(PATH);
    }
    let root = local::checked(index)?.parent().ok_or(PATH)?.to_owned();
    let file = local::checked(&root.join(relative))?;
    if !file.starts_with(&root) {
        return Err(PATH);
    }
    file.into_os_string().into_string().map_err(|_| PATH)
}

pub fn read(location: &str, limit: usize) -> Result<Vec<u8>, &'static str> {
    read_with_progress(location, limit, &|_| {})
}

pub(super) fn read_with_progress(
    location: &str,
    limit: usize,
    progress: &dyn Fn(crate::Progress),
) -> Result<Vec<u8>, &'static str> {
    if https(location) {
        remote::read(remote::url(location)?, limit, progress)
    } else {
        local::read(Path::new(location), limit)
    }
}

// Never fetch a preview from a URL. Resolve local resources under the
// index directory with the same no-links reader as local packages.
pub(super) fn preview(index: &str, icon: &str, limit: usize) -> Option<Vec<u8>> {
    if https(index)
        || icon.len() > 256
        || !icon.to_ascii_lowercase().ends_with(".png")
        || !icon.split('/').all(crate::paths::valid_part)
    {
        return None;
    }
    let base = Path::new(index).parent()?;
    local::read(&base.join(icon), limit).ok()
}
