//! The time of day where the user is.

use onlauncher_core::Clock;
use std::sync::LazyLock;

/// Whether the system counts to twelve. It is told when a program starts.
static TWELVE: LazyLock<bool> = LazyLock::new(|| counts_to_twelve(&format()));

/// Such as "18:20", or "6:20 PM" for those who are used to it.
pub fn now(clock: Clock) -> String {
    let (hour, minute) = local();
    clock.text(hour as u32, minute as u32, *TWELVE)
}

/// The time it was at a moment in Unix seconds.
pub fn at(clock: Clock, time: u64) -> String {
    let (hour, minute) = onlauncher_core::history::time_of_day(time);
    clock.text(hour, minute, *TWELVE)
}

pub fn hour() -> u32 {
    local().0 as u32
}

/// Reads a way to write the time, such as `%H:%M:%S`, or `h:mm:ss tt` on Windows.
fn counts_to_twelve(format: &str) -> bool {
    if format.contains('%') {
        return ["%r", "%p", "%P", "%I", "%l"].iter().any(|part| format.contains(part));
    }
    format.contains('h')
}

/// What `LC_ALL`, `LC_TIME` and `LANG` ask for, in this order.
#[cfg(unix)]
fn format() -> String {
    // SAFETY: the locale is freed only after its text was copied, and nothing else knows it. An empty name is the
    // one from the environment, and a locale that is not installed gives null.
    unsafe {
        let locale = libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), std::ptr::null_mut());
        if locale.is_null() {
            return String::new();
        }
        let format = std::ffi::CStr::from_ptr(libc::nl_langinfo_l(libc::T_FMT, locale)).to_string_lossy().into_owned();
        libc::freelocale(locale);
        format
    }
}

#[cfg(windows)]
fn format() -> String {
    use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_STIMEFORMAT};
    let mut text = [0; 80];
    // SAFETY: no name means the user's own settings, and the call gets the true size of the buffer.
    let length = unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_STIMEFORMAT, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..(length.max(1) - 1) as usize])
}

#[cfg(unix)]
fn local() -> (i32, i32) {
    // SAFETY: both calls only write to the values given here, and a zeroed `tm` is a valid one.
    unsafe {
        let seconds = libc::time(std::ptr::null_mut());
        let mut time: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &mut time);
        (time.tm_hour, time.tm_min)
    }
}

#[cfg(windows)]
fn local() -> (i32, i32) {
    // SAFETY: the call only writes to the value given here, and a zeroed `SYSTEMTIME` is a valid one.
    unsafe {
        let mut time = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time);
        (time.wHour.into(), time.wMinute.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_time_format_of_the_system() {
        // America, Britain, Greece and none at all, as Linux writes them.
        assert_eq!(
            ["%r", "%T", "%I:%M:%S %p", "%H:%M:%S", ""].map(counts_to_twelve),
            [true, false, true, false, false]
        );
        assert_eq!(["h:mm:ss tt", "HH:mm:ss"].map(counts_to_twelve), [true, false]);
        assert!(cfg!(windows) || format().contains('%'));
    }
}
