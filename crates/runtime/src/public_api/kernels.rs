//! The kernels that the programs can use: those of the project, and those that the software gives (ADR 0069).

use crate::public_api::{
    compare::{Compared, compare},
    error::{Code, Error, Held},
    file::path_of,
    hardware::{KINDS, Kind, Own},
    log,
};
use std::{
    borrow::Cow,
    ffi::{CStr, c_char},
    path::Path,
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};
use crate::kernel_selection::fastest_plan::kernels::Compiled;
use crate::kernel_selection::trees::Refused;

/// Each kernel, with the name of the kind of hardware that it is for.
type All = Vec<(&'static str, Arc<Compiled>)>;

static KERNELS: LazyLock<Mutex<All>> = LazyLock::new(|| {
    let own = KINDS.iter().flat_map(|kind| kind.kernels.iter().map(move |x| (kind, x)));
    let read = |(kind, (name, text, code, joined)): (&'static Kind, &'static Own)| match compiled(kind, name, text, Cow::Borrowed(code)) {
        Ok(x) => Some((kind.name, Arc::new(x.with_joined(joined.map(Cow::Borrowed))))),
        Err(why) => {
            log::say(log::WARNING, || format!("Trognon has a mistake: its kernel {name} is not used, because {why}"));
            None
        }
    };
    Mutex::new(own.filter_map(read).collect())
});

/// This kernel, when its description says nothing that this kind of hardware does not know.
fn compiled(kind: &Kind, name: &str, text: &str, code: Cow<'static, [u8]>) -> Result<Compiled, Refused> {
    let kernel = Compiled::new(name, text, code)?;
    (kind.check_needs)(&kernel.known.of)?;
    Ok(kernel)
}

/// The messages that the software can still read.
static SAID: Mutex<Vec<Held>> = Mutex::new(vec![]);

fn locked<T>(x: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing panics while it holds one of these, so what is inside is always whole.
    x.lock().unwrap_or_else(|x| x.into_inner())
}

/// The kernels for this kind of hardware, always in the same order.
pub fn kernels(kind: &Kind) -> Vec<Arc<Compiled>> {
    locked(&KERNELS).iter().filter(|x| x.0 == kind.name).map(|x| x.1.clone()).collect()
}

/// # Safety
/// `folder` is a text that ends with a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trognon_add_kernel(folder: *const c_char) -> Error {
    let added = if folder.is_null() { Err("trognon_add_kernel needs the path of a folder".into()) } else { add(&path_of(unsafe { CStr::from_ptr(folder) })) };
    let Err(why) = added else { return Error::NONE };
    let mut said = locked(&SAID);
    let held = Held::new(Code::WrongProgram, why);
    // The text stays where it is when the list grows.
    let error = said.iter().find(|x| x.is_same(&held)).map(Held::error);
    error.unwrap_or_else(|| {
        said.push(held);
        said.last().expect("it was just added").error()
    })
}

fn add(folder: &Path) -> Result<(), String> {
    let shown = folder.display();
    let text = std::fs::read_to_string(folder.join("description.lisp")).map_err(|x| format!("{shown}: description.lisp cannot be read: {x}"))?;
    // The name of the folder is that of the kernel, also when the path is `.`.
    let whole = folder.canonicalize().map_err(|x| format!("{shown}: {x}"))?;
    let name = whole.file_name().unwrap_or_default().to_string_lossy();
    let mut is_empty = true;
    for kind in KINDS {
        let read = |name: &str| (kind.code_in)(folder, name).map_err(|x| format!("{shown}: its code cannot be read: {x}"));
        let Some(code) = read("code")? else { continue };
        let joined = read("joined")?.map(Cow::Owned);
        is_empty = false;
        let kernel = Arc::new(compiled(kind, &name, &text, Cow::Owned(code)).map_err(|x| format!("{shown}: description.lisp: {x}"))?.with_joined(joined));
        if locked(&KERNELS).iter().any(|x| x.0 == kind.name && x.1.content == kernel.content) {
            continue;
        }
        match compare(&kernel, kind) {
            Compared::Right(count) => log::say(log::INFORMATION, || format!("{shown}: the kernel gives the results of the basic operations in {count} cases")),
            Compared::Not(why) => log::say(log::WARNING, || format!("{shown}: the kernel was not compared with the basic operations: {why}")),
            Compared::Wrong(why) => return Err(format!("{shown}: the kernel is refused: {why}")),
        }
        locked(&KERNELS).push((kind.name, kernel));
    }
    if is_empty {
        let kinds: Vec<&str> = KINDS.iter().map(|x| x.name).collect();
        return Err(format!("{shown}: there is no compiled code for {}", kinds.join(" or ")));
    }
    Ok(())
}
