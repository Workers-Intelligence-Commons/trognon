//! The part of the C interface of the CUDA driver that Trognon calls. Names and types come from cuda.h, without
//! their `cu` prefix.

use std::{
    ffi::{CStr, c_char, c_int, c_uint, c_void},
    sync::OnceLock,
};

pub type Pointer = *mut c_void;
/// A place in the memory of the card.
pub type Address = u64;

/// Memory of the processor that the card reads by itself.
pub const FOR_THE_CARD: c_uint = 2;
pub const SUCCESS: c_int = 0;
pub const OUT_OF_MEMORY: c_int = 2;
/// The driver could not turn PTX into code: wrong text, a version it does not know, or no compiler for it.
pub const BAD_CODE: [c_int; 3] = [218, 222, 221];
/// A code has nothing with this name.
pub const NOT_FOUND: c_int = 500;
/// After one of these, the driver refuses everything on this device: a read or a write outside of the memory, a
/// calculation stopped for its time, and the other faults of the threads.
pub const LOST: [c_int; 10] = [700, 702, 709, 710, 714, 715, 716, 717, 718, 719];
/// How many threads the card runs as one.
pub const WARP: c_int = 10;
/// The most threads of a group, bytes that they share, and groups of a launch in each direction.
pub const MOST_THREADS: c_int = 1;
pub const MOST_SHARED: c_int = 8;
pub const MOST_GROUPS: [c_int; 3] = [5, 6, 7];
/// How many units calculate.
pub const UNITS: c_int = 16;
/// Whether a piece of work can be too long.
pub const IS_LIMITED: c_int = 17;
/// The generation of the card, before and after the dot.
pub const GENERATION: [c_int; 2] = [75, 76];
/// Where the card sits in the machine, and not what it is: bus, slot, domain and the memory of the processors near it.
pub const WHERE: [c_int; 5] = [33, 34, 50, 131, 134];
/// More than there are attributes. The driver refuses a number that it does not know.
pub const ATTRIBUTES: c_int = 1000;

macro_rules! functions {
    ($(#[$about:meta])* $all:ident: $($name:ident = $c:literal ($($argument:ty),*);)*) => {
        $(#[$about])*
        pub struct $all { $(pub $name: unsafe extern "system" fn($($argument),*) -> c_int),* }
        impl $all {
            fn find(library: Pointer) -> Option<$all> {
                Some($all { $($name: unsafe {
                    let found = system::function(library, concat!($c, "\0").as_ptr().cast());
                    if found.is_null() { return None; }
                    std::mem::transmute::<Pointer, unsafe extern "system" fn($($argument),*) -> c_int>(found)
                }),* })
            }
        }
    };
}

/// None when this machine has no CUDA.
pub fn functions() -> Option<&'static Functions> {
    static FOUND: OnceLock<Option<Functions>> = OnceLock::new();
    let find = || Functions::find(unsafe { system::library(system::CUDA) }).filter(|cu| unsafe { (cu.init)(0) } == SUCCESS);
    FOUND.get_or_init(find).as_ref()
}

/// None when the driver is too old to have them.
pub fn graphs() -> Option<&'static Graphs> {
    static FOUND: OnceLock<Option<Graphs>> = OnceLock::new();
    FOUND.get_or_init(|| Graphs::find(unsafe { system::library(system::CUDA) })).as_ref()
}

/// The layout of `CUDA_KERNEL_NODE_PARAMS_v2`.
#[repr(C)]
pub struct Node {
    pub entry: Pointer,
    pub groups: [c_uint; 3],
    pub threads: [c_uint; 3],
    pub shared: c_uint,
    pub arguments: *mut *mut c_void,
    pub extra: *mut *mut c_void,
    pub kernel: Pointer,
    pub context: Pointer,
}

/// The version of the driver, that only the library which comes beside CUDA says. CUDA says only its own.
pub fn version_of_driver() -> Option<String> {
    type Do = unsafe extern "C" fn() -> c_int;
    type Get = unsafe extern "C" fn(*mut c_char, c_uint) -> c_int;
    unsafe {
        let library = system::library(system::ABOUT);
        let [start, get, stop] = [c"nvmlInit_v2", c"nvmlSystemGetDriverVersion", c"nvmlShutdown"].map(|x| system::function(library, x.as_ptr()));
        if start.is_null() || get.is_null() || stop.is_null() {
            return None;
        }
        let (start, get, stop) = (std::mem::transmute::<Pointer, Do>(start), std::mem::transmute::<Pointer, Get>(get), std::mem::transmute::<Pointer, Do>(stop));
        if start() != SUCCESS {
            return None;
        }
        // The size that nvml.h gives.
        let mut text = [0; 80];
        let is_right = get(text.as_mut_ptr(), text.len() as c_uint) == SUCCESS;
        stop();
        is_right.then(|| CStr::from_ptr(text.as_ptr()).to_string_lossy().into())
    }
}

#[cfg(unix)]
mod system {
    use super::*;
    unsafe extern "C" {
        fn dlopen(name: *const c_char, how: c_int) -> Pointer;
        fn dlsym(library: Pointer, name: *const c_char) -> Pointer;
    }
    pub const CUDA: &CStr = c"libcuda.so.1";
    pub const ABOUT: &CStr = c"libnvidia-ml.so.1";
    pub unsafe fn library(name: &CStr) -> Pointer {
        const NOW: c_int = 2;
        unsafe { dlopen(name.as_ptr(), NOW) }
    }
    pub unsafe fn function(library: Pointer, name: *const c_char) -> Pointer {
        if library.is_null() { library } else { unsafe { dlsym(library, name) } }
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(name: *const c_char) -> Pointer;
        fn GetProcAddress(library: Pointer, name: *const c_char) -> Pointer;
    }
    pub const CUDA: &CStr = c"nvcuda.dll";
    pub const ABOUT: &CStr = c"nvml.dll";
    pub unsafe fn library(name: &CStr) -> Pointer {
        unsafe { LoadLibraryA(name.as_ptr()) }
    }
    pub unsafe fn function(library: Pointer, name: *const c_char) -> Pointer {
        if library.is_null() { library } else { unsafe { GetProcAddress(library, name) } }
    }
}

functions! {
    /// The functions of the driver, found while running, so that the library also works without CUDA.
    Functions:
    init = "cuInit"(c_uint);
    version = "cuDriverGetVersion"(*mut c_int);
    device = "cuDeviceGet"(*mut c_int, c_int);
    name = "cuDeviceGetName"(*mut c_char, c_int, c_int);
    all_bytes = "cuDeviceTotalMem_v2"(*mut usize, c_int);
    attribute = "cuDeviceGetAttribute"(*mut c_int, c_int, c_int);
    place = "cuDeviceGetPCIBusId"(*mut c_char, c_int, c_int);
    keep_context = "cuDevicePrimaryCtxRetain"(*mut Pointer, c_int);
    leave_context = "cuDevicePrimaryCtxRelease_v2"(c_int);
    enter = "cuCtxPushCurrent_v2"(Pointer);
    leave = "cuCtxPopCurrent_v2"(*mut Pointer);
    free_bytes = "cuMemGetInfo_v2"(*mut usize, *mut usize);
    allocate = "cuMemAlloc_v2"(*mut Address, usize);
    free = "cuMemFree_v2"(Address);
    allocate_beside = "cuMemHostAlloc"(*mut Pointer, usize, c_uint);
    address_beside = "cuMemHostGetDevicePointer_v2"(*mut Address, Pointer, c_uint);
    free_beside = "cuMemFreeHost"(Pointer);
    write = "cuMemcpyHtoD_v2"(Address, *const c_void, usize);
    read = "cuMemcpyDtoH_v2"(*mut c_void, Address, usize);
    copy = "cuMemcpy"(Address, Address, usize);
    write_in_order = "cuMemcpyHtoDAsync_v2"(Address, *const c_void, usize, Pointer);
    read_in_order = "cuMemcpyDtoHAsync_v2"(*mut c_void, Address, usize, Pointer);
    load = "cuModuleLoadData"(*mut Pointer, *const c_void);
    unload = "cuModuleUnload"(Pointer);
    entry = "cuModuleGetFunction"(*mut Pointer, Pointer, *const c_char);
    new_stream = "cuStreamCreate"(*mut Pointer, c_uint);
    free_stream = "cuStreamDestroy_v2"(Pointer);
    wait = "cuStreamSynchronize"(Pointer);
    wait_for_all = "cuCtxSynchronize"();
    new_event = "cuEventCreate"(*mut Pointer, c_uint);
    free_event = "cuEventDestroy_v2"(Pointer);
    wait_for = "cuStreamWaitEvent"(Pointer, Pointer, c_uint);
    mark = "cuEventRecord"(Pointer, Pointer);
    wait_until = "cuEventSynchronize"(Pointer);
    between = "cuEventElapsedTime"(*mut f32, Pointer, Pointer);
    launch = "cuLaunchKernel"(Pointer, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, c_uint, Pointer, *mut *mut c_void, *mut *mut c_void);
}

functions! {
    /// Those that send many launches at once.
    Graphs:
    create = "cuGraphCreate"(*mut Pointer, c_uint);
    add = "cuGraphAddKernelNode_v2"(*mut Pointer, Pointer, *const Pointer, usize, *const Node);
    make_ready = "cuGraphInstantiateWithFlags"(*mut Pointer, Pointer, std::ffi::c_ulonglong);
    change = "cuGraphExecKernelNodeSetParams_v2"(Pointer, Pointer, *const Node);
    launch = "cuGraphLaunch"(Pointer, Pointer);
    free_ready = "cuGraphExecDestroy"(Pointer);
    free = "cuGraphDestroy"(Pointer);
}
