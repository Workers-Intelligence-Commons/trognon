//! The memory of the processor that this process can still take.

/// In bytes. The largest number when the system does not say it.
#[cfg(windows)]
pub fn free_bytes() -> u64 {
    // `MEMORYSTATUSEX` of the Windows headers.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        bytes: u32,
        load: u32,
        all: u64,
        free: u64,
        all_promised: u64,
        free_promised: u64,
        all_addresses: u64,
        free_addresses: u64,
        more: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(to: *mut Status) -> i32;
    }
    let mut x = Status { bytes: size_of::<Status>() as u32, ..Status::default() };
    if unsafe { GlobalMemoryStatusEx(&mut x) } == 0 { u64::MAX } else { x.free.min(x.free_promised) }
}

/// In bytes. The largest number when the system does not say it.
#[cfg(not(windows))]
pub fn free_bytes() -> u64 {
    let read = |x: &std::path::Path| std::fs::read_to_string(x).ok();
    let after = |text: &str, name: &str| -> Option<u64> { text.lines().find_map(|x| x.strip_prefix(name)?.split_whitespace().next()?.parse().ok()) };
    let machine = read("/proc/meminfo".as_ref()).and_then(|x| after(&x, "MemAvailable:")).map_or(u64::MAX, |x| x.saturating_mul(1024));
    // A container or a service can have less than the machine. Each group is also under the limits of those around it.
    let group = read("/proc/self/cgroup".as_ref()).and_then(|x| x.lines().find_map(|x| x.strip_prefix("0::/").map(str::to_owned)));
    let Some(group) = group else { return machine };
    let root = std::path::Path::new("/sys/fs/cgroup");
    let group = root.join(group);
    let limits = group.ancestors().take_while(|x| x.starts_with(root)).filter_map(|at| {
        let most: u64 = read(&at.join("memory.max"))?.trim().parse().ok()?;
        let used: u64 = read(&at.join("memory.current"))?.trim().parse().ok()?;
        // The system takes back what it only keeps of the files when a process needs it.
        let about = read(&at.join("memory.stat"))?;
        let files = after(&about, "inactive_file ")?.saturating_add(after(&about, "active_file ")?);
        Some(most.saturating_sub(used.saturating_sub(files)))
    });
    limits.fold(machine, u64::min)
}

/// The bytes that only this process has, without those that the driver keeps for the hardware. None when the system does not
/// say it.
pub fn own_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    let found: u64 = text.lines().find_map(|x| x.strip_prefix("RssAnon:")?.split_whitespace().next()?.parse().ok())?;
    Some(found.saturating_mul(1024))
}

/// Gives back to the system what this process freed. The allocator keeps it otherwise, and what is kept is missing for the
/// constants that the processor holds.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn give_back_freed() {
    unsafe extern "C" {
        fn malloc_trim(kept: usize) -> i32;
    }
    unsafe { malloc_trim(0) };
}

/// The allocators of the other systems have nothing to ask for this.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn give_back_freed() {}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page counts once it was written. Other programs also take and give memory, so only a large part of it is asked for.
    #[test]
    fn what_a_process_takes_is_not_free_any_more() {
        const BYTES: usize = 1 << 28;
        let before = free_bytes();
        if before == u64::MAX || before < 4 * BYTES as u64 {
            println!("NOT TESTED: the free memory of the processor, because the system does not say it or has too little");
            return;
        }
        let taken = std::hint::black_box(vec![1u8; BYTES]);
        let after = free_bytes();
        assert!(after < before - BYTES as u64 / 2, "{before} bytes were free, then {after} with {BYTES} more taken");
        drop(taken);
    }
}
