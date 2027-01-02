//! Turns code written for CUDA into PTX, while Trognon or its tests are built.
//!
//! NVIDIA does not let us give out its compiler. It is the library NVRTC of CUDA 13, for example from the
//! package `nvidia-cuda-nvrtc` of PyPI. TROGNON_NVRTC says where its file is when the system does not find it.

use std::{
    env,
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr::{null, null_mut},
};

type Program = *mut c_void;

/// The oldest cards that this compiler knows. The driver turns the result into code for any newer card.
const CARDS: &CStr = c"--gpu-architecture=compute_75";

pub fn compile(name: &str, text: &str, more: &[&CStr]) -> String {
    let file = env::var("TROGNON_NVRTC").unwrap_or(if cfg!(windows) { "nvrtc64_130_0.dll" } else { "libnvrtc.so.13" }.into());
    let library = system::open(&CString::new(file.clone()).unwrap());
    assert!(!library.is_null(), "{file} was not found. Building the CUDA backend needs NVRTC; TROGNON_NVRTC says where it is");
    let find = |name: &CStr| {
        let function = system::find(library, name);
        assert!(!function.is_null(), "{file} has no {name:?}");
        function
    };
    // The types are those of nvrtc.h.
    type Create = unsafe extern "C" fn(*mut Program, *const c_char, *const c_char, c_int, *const *const c_char, *const *const c_char) -> c_int;
    type Compile = unsafe extern "C" fn(Program, c_int, *const *const c_char) -> c_int;
    type Size = unsafe extern "C" fn(Program, *mut usize) -> c_int;
    type Get = unsafe extern "C" fn(Program, *mut c_char) -> c_int;
    unsafe {
        let create: Create = std::mem::transmute(find(c"nvrtcCreateProgram"));
        let compile: Compile = std::mem::transmute(find(c"nvrtcCompileProgram"));
        let read = |size: &CStr, get: &CStr, program: Program| {
            let (size, get): (Size, Get) = (std::mem::transmute(find(size)), std::mem::transmute(find(get)));
            let mut bytes = 0;
            assert_eq!(size(program, &mut bytes), 0);
            let mut text = vec![0u8; bytes + 1];
            assert_eq!(get(program, text.as_mut_ptr().cast()), 0);
            CStr::from_bytes_until_nul(&text).unwrap().to_str().unwrap().to_owned()
        };
        let (text, title) = (CString::new(text).unwrap(), CString::new(name).unwrap());
        let mut program = null_mut();
        assert_eq!(create(&mut program, text.as_ptr(), title.as_ptr(), 0, null(), null()), 0);
        // Each operation is rounded as it is written, and follows IEEE 754 (ADR 0053).
        let all = [CARDS, c"--relocatable-device-code=true", c"--fmad=false", c"--ftz=false", c"--prec-div=true"];
        let options: Vec<*const c_char> = all.iter().chain(more).map(|x| x.as_ptr()).collect();
        let code = compile(program, options.len() as c_int, options.as_ptr());
        assert_eq!(code, 0, "{name} does not compile:\n{}", read(c"nvrtcGetProgramLogSize", c"nvrtcGetProgramLog", program));
        read(c"nvrtcGetPTXSize", c"nvrtcGetPTX", program)
    }
}

#[cfg(unix)]
mod system {
    use super::*;
    unsafe extern "C" {
        fn dlopen(name: *const c_char, how: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    pub fn open(name: &CStr) -> *mut c_void {
        const NOW: c_int = 2;
        unsafe { dlopen(name.as_ptr(), NOW) }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        unsafe { dlsym(library, name.as_ptr()) }
    }
}
#[cfg(windows)]
mod system {
    use super::*;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn SetDllDirectoryA(folder: *const c_char) -> c_int;
        fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    pub fn open(name: &CStr) -> *mut c_void {
        // NVRTC loads a second library, which sits beside it.
        if let Some(folder) = std::path::Path::new(name.to_str().unwrap()).parent().filter(|x| x.is_absolute()) {
            let folder = CString::new(folder.to_str().unwrap()).unwrap();
            unsafe { SetDllDirectoryA(folder.as_ptr()) };
        }
        unsafe { LoadLibraryA(name.as_ptr()) }
    }
    pub fn find(library: *mut c_void, name: &CStr) -> *mut c_void {
        unsafe { GetProcAddress(library, name.as_ptr()) }
    }
}
