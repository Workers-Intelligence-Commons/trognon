//! What a choice depends on, as names and values that a person can read.

/// Each name is there once.
pub type Facts = Vec<(String, String)>;

/// A value goes on one line.
pub fn cleaned(all: Vec<(&'static str, String)>) -> Facts {
    let value = |x: String| x.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_owned();
    all.into_iter().map(|(name, x)| (name.to_owned(), value(x))).collect()
}

/// The system and the processor, because they send the work to the hardware.
pub fn of_system() -> Vec<(&'static str, String)> {
    vec![("system.name", std::env::consts::OS.into()), ("system.version", version()), ("processor", processor())]
}

#[cfg(windows)]
fn version() -> String {
    // `OSVERSIONINFOW` of the Windows headers.
    #[repr(C)]
    struct Version {
        bytes: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        more: [u16; 128],
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(to: *mut Version) -> i32;
    }
    let mut x = Version { bytes: size_of::<Version>() as u32, major: 0, minor: 0, build: 0, platform: 0, more: [0; 128] };
    unsafe { RtlGetVersion(&mut x) };
    format!("{}.{}.{}", x.major, x.minor, x.build)
}
#[cfg(not(windows))]
fn version() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or("unknown".into())
}

#[cfg(target_arch = "x86_64")]
fn processor() -> String {
    use std::arch::x86_64::__cpuid;
    #[allow(unused_unsafe)] // Older compilers want it.
    let ask = |x| unsafe { __cpuid(x) };
    if ask(0x8000_0000).eax < 0x8000_0004 {
        return "x86_64".into();
    }
    let name: Vec<u8> = (0x8000_0002..=0x8000_0004).map(ask).flat_map(|x| [x.eax, x.ebx, x.ecx, x.edx]).flat_map(u32::to_le_bytes).take_while(|&x| x != 0).collect();
    String::from_utf8_lossy(&name).into()
}
#[cfg(not(target_arch = "x86_64"))]
fn processor() -> String {
    let all = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model = all.lines().filter(|x| ["CPU implementer", "CPU part", "CPU variant", "model name"].iter().any(|y| x.starts_with(y)));
    let mut model: Vec<&str> = model.filter_map(|x| x.split(':').nth(1)).map(str::trim).collect();
    model.sort_unstable();
    model.dedup();
    format!("{} {}", std::env::consts::ARCH, model.join(" "))
}
