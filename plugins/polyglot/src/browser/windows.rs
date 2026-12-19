use super::*;
use raw_window_handle::{RawWindowHandle, Win32WindowHandle, WindowHandle};
use std::{cell::Cell, num::NonZeroIsize};
use webview2_com::{
    LaunchingExternalUriSchemeEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    PermissionRequestedEventHandler, take_pwstr,
};
use windows_core::{Interface, PWSTR};
use wry::{
    NewWindowResponse, Rect, Theme, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
    dpi::{PhysicalPosition, PhysicalSize},
};

pub struct Browser {
    web: WebView,
    site: Site,
    area: Cell<Option<Area>>,
}

impl Browser {
    pub fn new(
        hwnd: isize,
        cache: &Path,
        site: Site,
        token: u64,
        events: Sender<Event>,
    ) -> Option<Self> {
        let parent = Win32WindowHandle::new(NonZeroIsize::new(hwnd)?);
        // The plugin window owns the foreground task. Never retain a borrowed
        // window handle or call back into the GPUI tree from a WebView event.
        let handle = unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(parent)) };
        // Refuse inherited global overrides before even bringing up Edge.
        if [
            "WEBVIEW2_USER_DATA_FOLDER",
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
        {
            return None;
        }
        let dir = cache.join("webview2");
        std::fs::create_dir_all(&dir).ok()?;
        let expected = cache
            .parent()?
            .canonicalize()
            .ok()?
            .join("cache")
            .join("webview2");
        if dir.canonicalize().ok()? != expected {
            return None;
        }
        let mut profile = WebContext::new(Some(dir));
        let web = WebViewBuilder::new_with_web_context(&mut profile)
            .with_visible(false)
            .with_focused(false)
            .with_incognito(true)
            .with_general_autofill_enabled(false)
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
            .with_browser_extensions_enabled(false)
            .with_additional_browser_args(
                "--disable-background-networking --disable-sync --no-first-run",
            )
            .with_devtools(false)
            .with_clipboard(false)
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_navigation_handler(move |uri| site.allows(&uri))
            .build_as_child(&handle)
            .ok()?;
        // No initial URL. Older runtimes missing a required safeguard fall
        // back to the explicit open-in-browser button before any navigation.
        // Group policy can redirect the profile even with an explicit WebContext.
        let mut actual = PWSTR::null();
        let mut private = false.into();
        unsafe {
            web.environment()
                .cast::<ICoreWebView2Environment7>()
                .ok()?
                .UserDataFolder(&mut actual)
                .ok()?;
        }
        let actual = take_pwstr(actual);
        unsafe {
            web.webview()
                .cast::<ICoreWebView2_13>()
                .ok()?
                .Profile()
                .ok()?
                .IsInPrivateModeEnabled(&mut private)
                .ok()?;
        }
        if !private.as_bool()
            || !Path::new(&actual)
                .canonicalize()
                .ok()?
                .starts_with(expected)
        {
            return None;
        }
        protect(&web, site, token, events).ok()?;
        Some(Self {
            web,
            site,
            area: Cell::new(None),
        })
    }

    pub fn load(&self) -> bool {
        self.web.load_url(self.site.url()).is_ok()
    }

    pub fn show(&self, area: Option<Area>) -> bool {
        if self.area.get() == area {
            return true;
        }
        if let Some(a) = area {
            let bounds = Rect {
                position: PhysicalPosition::new(a.x, a.y).into(),
                size: PhysicalSize::new(a.width, a.height).into(),
            };
            if self.web.set_bounds(bounds).is_err() {
                return false;
            }
            if self.area.get().is_none_or(|last| last.dark != a.dark) {
                let _ = self
                    .web
                    .set_theme(if a.dark { Theme::Dark } else { Theme::Light });
            }
        }
        if self.area.get().is_some() != area.is_some()
            && self.web.set_visible(area.is_some()).is_err()
        {
            return false;
        }
        self.area.set(area);
        true
    }
}

fn protect(
    view: &WebView,
    site: Site,
    token: u64,
    events: Sender<Event>,
) -> windows_core::Result<()> {
    let web = view.webview();
    let mut cookie = 0;
    // All COM objects and handlers remain on the foreground STA. The only
    // value crossing into GPUI from a page is its navigation success flag.
    unsafe {
        let settings = web.Settings()?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetIsBuiltInErrorPageEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings4>()?
            .SetIsPasswordAutosaveEnabled(false)?;
        view.controller()
            .cast::<ICoreWebView2Controller4>()?
            .SetAllowExternalDrop(false)?;
        web.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut cookie,
        )?;
        web.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut cookie,
            )?;
        web.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let address = take_pwstr(uri);
                    if !matches!(address.as_str(), "about:blank" | "about:srcdoc")
                        && !site.allows(&address)
                    {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut cookie,
        )?;
        web.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut success = false.into();
                    args.IsSuccess(&mut success)?;
                    let mut status = 0;
                    args.cast::<ICoreWebView2NavigationCompletedEventArgs2>()?
                        .HttpStatusCode(&mut status)?;
                    let ok = success.as_bool() && (200..400).contains(&status);
                    let _ = events.try_send(Event::Loaded(site, token, ok));
                }
                Ok(())
            })),
            &mut cookie,
        )?;
    }
    Ok(())
}
