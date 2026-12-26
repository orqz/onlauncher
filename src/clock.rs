//! The time of day where the user is.

/// Such as "18:20".
pub fn now() -> String {
    let (hour, minute) = local();
    format!("{hour:02}:{minute:02}")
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
