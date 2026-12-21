//! The browser as a plain executable. See `lib.rs`; on Windows the sandboxed
//! build is `bootstrap.exe` with `ploceus_browser.dll` instead.

fn main() -> std::process::ExitCode {
    let code = ploceus_browser::run_browser(std::ptr::null_mut());
    (code.clamp(0, 255) as u8).into()
}
