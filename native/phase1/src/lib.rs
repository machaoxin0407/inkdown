/// Point-in-time process check. A clean Windows image is still required for acceptance.
pub fn check_modules() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleW(name: *const u16) -> *mut std::ffi::c_void;
        }
        for module in [
            "WebView2Loader.dll",
            "EmbeddedBrowserWebView.dll",
            "msedge.dll",
        ] {
            let name: Vec<_> = module.encode_utf16().chain([0]).collect();
            // SAFETY: the buffer is NUL-terminated and alive until the call returns.
            let handle = unsafe { GetModuleHandleW(name.as_ptr()) };
            assert!(handle.is_null(), "Unexpected module: {module}");
        }
        println!("PASS no known WebView2 module loaded in this process");
    }
}
