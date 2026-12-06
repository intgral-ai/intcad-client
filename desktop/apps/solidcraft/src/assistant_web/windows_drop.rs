//! Read WebView2's OS-backed File objects. The page never supplies paths as strings.
#![allow(unsafe_code)]

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::PathBuf;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2,
};
use webview2_com::{CoTaskMemPWSTR, WebMessageReceivedEventHandler, take_pwstr};
use windows_core::{Interface as _, PWSTR};
use wry::WebViewExtWindows as _;

pub(super) const FILE_DROP: &str = r#"{"type":"drop_files_native"}"#;

pub(super) fn register(
    view: &wry::WebView,
    receive: impl Fn(Vec<PathBuf>) + 'static,
) -> windows_core::Result<()> {
    let source = super::page_address(true);
    // SAFETY: the WebView2 and callback are used on the owning UI thread. The event source keeps
    // the callback alive until the view is destroyed. WebView2 allocates the returned strings
    // with CoTaskMemAlloc, and each is freed by its CoTaskMemPWSTR owner.
    unsafe {
        view.webview().add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let Ok(extended) = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>() else {
                    return Ok(());
                };
                let Ok(objects) = extended.AdditionalObjects() else {
                    return Ok(());
                };
                let mut count = 0;
                objects.Count(&mut count)?;
                if count == 0 {
                    return Ok(());
                }
                let mut message = PWSTR::null();
                args.TryGetWebMessageAsString(&mut message)?;
                if take_pwstr(message) != FILE_DROP {
                    return Ok(());
                }
                let mut url = PWSTR::null();
                args.Source(&mut url)?;
                if take_pwstr(url) != source {
                    return Ok(());
                }
                let mut paths = Vec::new();
                for index in 0..count {
                    let Ok(file) = objects
                        .GetValueAtIndex(index)
                        .and_then(|object| object.cast::<ICoreWebView2File>())
                    else {
                        continue;
                    };
                    let mut raw_path = PWSTR::null();
                    let result = file.Path(&mut raw_path);
                    let path = CoTaskMemPWSTR::from(raw_path);
                    if result.is_err() {
                        continue;
                    }
                    let path_ref = path.as_ref();
                    let path = path_ref.as_pcwstr();
                    if !path.is_null() {
                        let path = PathBuf::from(OsString::from_wide(path.as_wide()));
                        if path.is_absolute() {
                            paths.push(path);
                        }
                    }
                }
                if !paths.is_empty() {
                    receive(paths);
                }
                Ok(())
            })),
            &mut 0,
        )
    }
}
