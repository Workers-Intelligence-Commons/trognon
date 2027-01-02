//! How long the hardware can be kept busy at once, as the machine says it (ADR 0064).

use std::time::Duration;

/// The fastest screen that a description of a screen (EDID) can speak of: 255 pictures each second, and 255 more. It
/// serves where nothing says which screen there is, so that no screen waits.
const FASTEST: f64 = 510.0;

/// `place` is where the hardware sits, as PCI writes it, for example 0000:04:00.0. `is_limited` is what the driver of the
/// hardware says, when it says whether a piece of work can be too long. A screen has to stay usable also when it says no.
pub fn longest(place: &str, is_limited: Option<bool>) -> Duration {
    of_machine(place, is_limited)
}

fn picture(each_second: f64) -> Duration {
    Duration::from_secs_f64(1.0 / each_second)
}

/// The most pictures each second that a screen can show, from its description. None when it does not say.
#[cfg_attr(windows, allow(dead_code))]
fn fastest(about: &[u8]) -> Option<f64> {
    let mut found: Vec<f64> = vec![];
    for (k, block) in about.chunks_exact(128).enumerate() {
        // The first block has four parts of 18 bytes. One that adds to it says where its own begin.
        let from = match (k, block[0]) {
            (0, _) => 54,
            (_, 2) if block[2] >= 4 => block[2] as usize,
            _ => continue,
        };
        for part in block[from..127].chunks_exact(18) {
            let number = |low: usize, high: usize, shift: u8| (part[low] as u32 | (part[high] as u32 >> shift & 15) << 8) as f64;
            let clock = u16::from_le_bytes([part[0], part[1]]) as f64 * 10_000.0;
            if clock > 0.0 {
                let (width, height) = (number(2, 4, 4) + number(3, 4, 0), number(5, 7, 4) + number(6, 7, 0));
                found.push(clock / (width * height));
            } else if part[3] == 0xFD {
                found.push(part[6] as f64 + if part[4] & 2 != 0 { 255.0 } else { 0.0 });
            }
        }
    }
    found.into_iter().filter(|x| x.is_finite() && *x > 0.0).reduce(f64::max)
}

#[cfg(not(windows))]
fn of_machine(place: &str, is_limited: Option<bool>) -> Duration {
    from_files(std::path::Path::new("/sys"), place, is_limited)
}

/// What Linux says in its files.
#[cfg(not(windows))]
fn from_files(system: &std::path::Path, place: &str, is_limited: Option<bool>) -> Duration {
    use std::fs::{canonicalize, read, read_dir, read_to_string};
    let mut screens = vec![];
    let mut is_known = false;
    for entry in read_dir(system.join("class/drm")).into_iter().flatten().flatten() {
        let output = entry.path();
        // Each output of a card has a folder, whose `device` is the card, whose own `device` is the hardware.
        let Ok(hardware) = canonicalize(output.join("device/device")) else { continue };
        let Ok(state) = read_to_string(output.join("status")) else { continue };
        if hardware.file_name().is_none_or(|x| !x.eq_ignore_ascii_case(place)) {
            continue;
        }
        is_known = true;
        if state.trim() == "connected" {
            screens.push(read(output.join("edid")).ok().and_then(|x| fastest(&x)).unwrap_or(FASTEST));
        }
    }
    if let Some(each_second) = screens.into_iter().reduce(f64::max) {
        return picture(each_second);
    }
    if is_limited == Some(false) {
        return Duration::MAX;
    }
    let driver = canonicalize(system.join("bus/pci/devices").join(place).join("driver")).ok();
    let driver = driver.as_ref().and_then(|x| x.file_name()?.to_str());
    match driver {
        // Without a screen, only the driver stops what is too long. It takes one number, or one for each kind of work.
        Some("amdgpu") if is_known => {
            let said = read_to_string(system.join("module/amdgpu/parameters/lockup_timeout")).unwrap_or_default();
            let all: Vec<i64> = said.trim().split(',').map(|x| x.trim().parse().unwrap_or(0)).collect();
            // 0 is the default, that the driver documents, and less than 0 is no limit.
            let all = all.into_iter().map(|x| if x == 0 { 2000 } else { x }).filter(|x| *x > 0);
            all.min().map_or(Duration::MAX, |x| Duration::from_millis(x as u64))
        }
        _ => picture(FASTEST),
    }
}

/// Windows does not say simply which hardware shows which screen, so all of them count.
#[cfg(windows)]
fn of_machine(_: &str, is_limited: Option<bool>) -> Duration {
    use std::{ffi::c_void, ptr::null_mut};
    // `DISPLAY_DEVICEA` and `DEVMODEA` of the Windows headers.
    #[repr(C)]
    struct Output {
        bytes: u32,
        name: [u8; 32],
        about: [u8; 128],
        flags: u32,
        id: [u8; 128],
        key: [u8; 128],
    }
    #[repr(C)]
    struct Mode {
        name: [u8; 32],
        versions: [u16; 2],
        bytes: u16,
        more: u16,
        before: [u8; 64],
        bits: u32,
        size: [u32; 2],
        flags: u32,
        each_second: u32,
        after: [u32; 8],
    }
    const _: () = assert!(size_of::<Mode>() == 156 && std::mem::offset_of!(Mode, each_second) == 120);
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayDevicesA(of: *const u8, number: u32, to: *mut Output, flags: u32) -> i32;
        fn EnumDisplaySettingsA(of: *const u8, which: u32, to: *mut Mode) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueA(root: isize, key: *const u8, name: *const u8, flags: u32, kind: *mut u32, to: *mut c_void, bytes: *mut u32) -> i32;
    }
    const NOW: u32 = u32::MAX;
    const IS_USED: u32 = 1;
    let mut screens = vec![];
    for number in 0.. {
        let mut output: Output = unsafe { std::mem::zeroed() };
        output.bytes = size_of::<Output>() as u32;
        if unsafe { EnumDisplayDevicesA(null_mut(), number, &mut output, 0) } == 0 {
            break;
        }
        if output.flags & IS_USED != 0 {
            let mut mode: Mode = unsafe { std::mem::zeroed() };
            mode.bytes = size_of::<Mode>() as u16;
            let is_said = unsafe { EnumDisplaySettingsA(output.name.as_ptr(), NOW, &mut mode) } != 0;
            // 0 and 1 are the usual speed of the screen, whatever it is.
            screens.push(if is_said && mode.each_second > 1 { mode.each_second as f64 } else { FASTEST });
        }
    }
    if let Some(each_second) = screens.into_iter().reduce(f64::max) {
        return picture(each_second);
    }
    if is_limited == Some(false) {
        return Duration::MAX;
    }
    // Without a screen, Windows stops what is longer than this number of seconds, and than 2 when nobody wrote it.
    let (mut seconds, mut bytes) = (0u32, 4u32);
    let (key, name) = (c"SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers", c"TdrDelay");
    // HKEY_LOCAL_MACHINE, and only a number of 32 bits.
    let found = unsafe { RegGetValueA(0x8000_0002u32 as i32 as isize, key.as_ptr().cast(), name.as_ptr().cast(), 0x10, null_mut(), (&raw mut seconds).cast(), &mut bytes) };
    Duration::from_secs(if found == 0 && seconds > 0 { seconds as u64 } else { 2 })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs::{create_dir_all, remove_dir_all, write},
        os::unix::fs::symlink,
        path::PathBuf,
    };

    const PLACE: &str = "0000:04:00.0";

    /// The description of a screen that shows 1920 × 1080 at 60 Hz, as its standard writes it, and that can go up to `most`.
    fn screen(most: Option<u8>) -> Vec<u8> {
        let mut all = vec![0; 128];
        all[54..62].copy_from_slice(&[0x02, 0x3A, 0x80, 0x18, 0x71, 0x38, 0x2D, 0x40]);
        if let Some(most) = most {
            all[72..79].copy_from_slice(&[0, 0, 0, 0xFD, 0, 40, most]);
        }
        all
    }

    /// A folder with what Linux would say. An output is its state and the description of its screen.
    fn machine(name: &str, driver: &str, timeout: &str, outputs: &[(&str, Vec<u8>)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("trognon-screen-{}-{name}", std::process::id()));
        let _ = remove_dir_all(&root);
        let hardware = root.join("devices").join(PLACE);
        for folder in [hardware.clone(), root.join("bus/pci/drivers").join(driver), root.join("bus/pci/devices"), root.join("module/amdgpu/parameters")] {
            create_dir_all(folder).unwrap();
        }
        symlink(root.join("bus/pci/drivers").join(driver), hardware.join("driver")).unwrap();
        symlink(&hardware, root.join("bus/pci/devices").join(PLACE)).unwrap();
        write(root.join("module/amdgpu/parameters/lockup_timeout"), timeout).unwrap();
        let card = root.join("class/drm/card0");
        create_dir_all(&card).unwrap();
        symlink(&hardware, card.join("device")).unwrap();
        for (k, (state, about)) in outputs.iter().enumerate() {
            let output = root.join(format!("class/drm/card0-DP-{k}"));
            create_dir_all(&output).unwrap();
            symlink(&card, output.join("device")).unwrap();
            write(output.join("status"), format!("{state}\n")).unwrap();
            write(output.join("edid"), about).unwrap();
        }
        root
    }

    #[test]
    fn the_limit_is_what_the_machine_says() {
        let none = || ("disconnected", vec![]);
        for (name, driver, timeout, is_limited, outputs, each_second_or_time) in [
            ("one screen", "amdgpu", "\n", None, vec![("connected", screen(None)), none()], Ok(60.0)),
            ("the fastest of two", "amdgpu", "\n", None, vec![("connected", screen(None)), ("connected", screen(Some(144)))], Ok(144.0)),
            ("a screen that says nothing", "nvidia", "\n", None, vec![("connected", vec![])], Ok(FASTEST)),
            ("no screen", "amdgpu", "\n", None, vec![none()], Err(Duration::from_secs(2))),
            ("no screen and a time", "amdgpu", "9000,700,-1,0\n", None, vec![none()], Err(Duration::from_millis(700))),
            ("no screen and no limit", "amdgpu", "-1\n", None, vec![none()], Err(Duration::MAX)),
            ("nothing is known", "nvidia", "\n", None, vec![], Ok(FASTEST)),
            ("no limit but a screen", "nvidia", "\n", Some(false), vec![("connected", screen(None))], Ok(60.0)),
            ("no limit and no screen", "nvidia", "\n", Some(false), vec![none()], Err(Duration::MAX)),
            ("a limit that nobody says", "nvidia", "\n", Some(true), vec![none()], Ok(FASTEST)),
        ] {
            let root = machine(name, driver, timeout, &outputs);
            let found = from_files(&root, PLACE, is_limited);
            remove_dir_all(&root).unwrap();
            let wanted = each_second_or_time.map_or_else(|x| x, picture);
            assert!(found.abs_diff(wanted) < Duration::from_micros(1), "{name}: {found:?} instead of {wanted:?}");
        }
    }
}
