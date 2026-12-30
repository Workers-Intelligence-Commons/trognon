//! Software gives its own kernels (ADR 0069). They stay for the whole process, so this file has only one test.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::{Mutex, mpsc::{Sender, channel}},
    time::Duration,
};
use trognon::kernel_selection::{assembler::description::Description, plan::kernels::settings};
use trognon_tests::{Random, compiled, header::*, kernels_of, machines, say};

static LOGS: Mutex<Vec<String>> = Mutex::new(vec![]);
extern "C" fn log(_: c_int, message: *const c_char, _: *mut c_void) {
    LOGS.lock().unwrap().push(unsafe { CStr::from_ptr(message) }.to_string_lossy().into_owned());
}

/// A folder as an author gives it: its description, and its code once compiled.
fn folder(from: &Path, code: &str, to: PathBuf) -> PathBuf {
    fs::create_dir_all(&to).unwrap();
    fs::copy(from.join("description.toml"), to.join("description.toml")).unwrap();
    fs::copy(from.join(code), to.join("code").with_extension(Path::new(code).extension().unwrap())).unwrap();
    // What the same author compiled to be joined, when they did.
    let (stem, end) = code.split_once('.').unwrap();
    let joined = if stem == "code" { "joined".into() } else { format!("{stem}_joined") };
    let joined = from.join(format!("{joined}.{end}"));
    if joined.exists() {
        fs::copy(joined, to.join(format!("joined.{end}"))).unwrap();
    }
    to
}
fn add(folder: &Path) -> (c_int, String) {
    let folder = CString::new(folder.to_str().unwrap()).unwrap();
    let error = unsafe { trognon_add_kernel(folder.as_ptr()) };
    (error.code, error.text())
}

extern "C" fn done(error: Error, to: *mut c_void) {
    let to = unsafe { &*to.cast::<Sender<(c_int, String)>>() }.clone();
    let _ = to.send((error.code, error.text()));
}

/// Large enough for a kernel to be clearly faster than the basic operations.
const ROWS: u32 = 256;
const TERMS: u32 = 256;

/// Runs a matrix product written with the header only, and gives what the file of the fastest kernels says of it.
fn product(file: &Path) -> String {
    let _ = fs::remove_file(file);
    let path = CString::new(file.to_str().unwrap()).unwrap();
    let mut random = Random(5);
    // Whole numbers this small are exact in any order.
    let [a, b] = [0; 2].map(|_| (0..ROWS * TERMS).map(|_| random.below(17) as f32 - 8.0).collect::<Vec<f32>>());
    let mut found = vec![0f32; (ROWS * ROWS) as usize];
    unsafe {
        trognon_write_kernels_cache(path.as_ptr());
        let program = trognon_begin();
        let (rows, terms) = (trognon_number(ROWS as f64), trognon_number(TERMS as f64));
        let (i, j, k) = (trognon_in_(rows), trognon_in_(rows), trognon_in_(terms));
        let [x, y] = [0; 2].map(|_| trognon_given_(3, 2, [rows, terms].as_ptr()));
        let before = trognon_before_(k, trognon_number(0.0));
        trognon_next(before, trognon_add_(before, trognon_multiply_(trognon_at_(x, 2, [i, k].as_ptr()), trognon_at_(y, 2, [j, k].as_ptr()))));
        let z = trognon_for_all_(trognon_last(before), 2, [i, j].as_ptr());
        assert_eq!(trognon_end(program).code, NO_ERROR);
        let run = trognon_new_run(program);
        trognon_read_from(run, x, a.as_ptr().cast());
        trognon_read_from(run, y, b.as_ptr().cast());
        trognon_write_to_(run, z, 3, found.as_mut_ptr().cast());
        let (sender, ended) = channel::<(c_int, String)>();
        trognon_callback_when_done(run, done, (&raw const sender).cast_mut().cast());
        assert_eq!(trognon_start(run).code, NO_ERROR);
        assert_eq!(ended.recv_timeout(Duration::from_secs(20)).expect("a run that has started ends"), (NO_ERROR, String::new()));
        trognon_free_run(run);
        trognon_free_program(program);
    }
    for (n, found) in found.iter().enumerate() {
        let (i, j) = (n / ROWS as usize, n % ROWS as usize);
        let right: f32 = (0..TERMS as usize).map(|k| a[i * TERMS as usize + k] * b[j * TERMS as usize + k]).sum();
        assert_eq!(*found, right, "at {i}, {j}");
    }
    fs::read_to_string(file).unwrap()
}

#[test]
fn software_gives_its_own_kernels() {
    let Some((on, _)) = machines().into_iter().next() else { return };
    let kind = on.facts().iter().find(|x| x.0 == "gpu.interface").unwrap().1.clone();
    drop(on);
    // The program of this test is a matrix product, so it needs this kernel among those of the tests.
    let kernel = Path::new(env!("OUT_DIR")).join("kernels").join(&kind).join("matrix_product");
    if !kernel.is_dir() {
        say(&format!("NOT TESTED: a kernel given by software on {kind}, because the tests have no kernel for it"));
        return;
    }
    unsafe { trognon_callback_for_logs(2, Some(log), null_mut()) };
    let top = std::env::temp_dir().join(format!("trognon-given-{}", std::process::id()));
    let name = kernel.file_name().unwrap();
    let file = top.join("fastest");
    // The project can have kernels for the same product, so what the file says of the kernels has to stay the same when one is
    // refused.
    let known = |text: &str| text.lines().filter(|x| x.starts_with("kernels = ")).map(str::to_owned).chain([text.matches("plan.kernel.").count().to_string()]).collect::<Vec<_>>();
    fs::create_dir_all(&top).unwrap();
    let before = known(&product(&file));

    // Folders that are not whole: each one says what is missing, and nothing else changes.
    let empty = top.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let code = format!("code.{}", compiled(&kind));
    let no_code = folder(&kernel, &code, top.join("no_code"));
    fs::remove_file(no_code.join(&code)).unwrap();
    let broken = folder(&kernel, &code, top.join("broken"));
    fs::write(broken.join("description.toml"), "kernel = [").unwrap();
    for (wrong, why) in [(top.join("nowhere"), "description.toml"), (empty, "description.toml"), (no_code, "no compiled code"), (broken, "description.toml")] {
        let (code, text) = add(&wrong);
        assert!(code == 1 && text.contains(why) && text.contains(wrong.to_str().unwrap()), "{code} {text}");
    }
    // The functions of a kernel for CUDA have its name, so this one has none. The message says which one was looked for.
    if kind == "cuda" {
        let other = folder(&kernel, &code, top.join("other_name"));
        let text = fs::read_to_string(other.join("description.toml")).unwrap();
        fs::write(other.join("description.toml"), text.replace(&format!("kernel = \"{}\"", name.to_str().unwrap()), "kernel = \"other_name\"")).unwrap();
        let (code, text) = add(&other);
        assert!(code == 1 && text.contains("no function named other_name_"), "{code} {text}");
    }
    // Each kernel with a mistake is refused, with the place where it is wrong.
    let mistakes: Vec<String> = fs::read_dir(&kernel).unwrap().map(|x| x.unwrap().file_name().into_string().unwrap()).filter(|x| x.starts_with("mistake_") && !x.contains("_joined") && x.ends_with(compiled(&kind))).collect();
    assert!(!mistakes.is_empty());
    let mut unseen = vec![];
    for mistake in mistakes {
        let (code, text) = add(&folder(&kernel, &mistake, top.join(&mistake).join(name)));
        println!("{mistake}: {code} {text}{}", LOGS.lock().unwrap().drain(..).map(|x| format!("\n  {x}")).collect::<String>());
        if code == 0 {
            unseen.push(mistake.clone());
        } else {
            assert!(code == 1 && text.contains(" at [") && text.contains("the basic operations give"), "{text}");
        }
        // The right code, when only the one to which something is joined has the mistake.
        let half = folder(&kernel, &mistake, top.join(format!("{mistake}_joined")).join(name));
        fs::copy(kernel.join(format!("code.{}", compiled(&kind))), half.join(format!("code.{}", compiled(&kind)))).unwrap();
        let (code, text) = add(&half);
        LOGS.lock().unwrap().clear();
        assert!(code == 1 && text.contains("when something is joined to it") && text.contains(" at ["), "{mistake}: {code} {text}");
    }
    assert!(unseen.is_empty(), "these wrong kernels are accepted: {unseen:?}");
    assert_eq!(known(&product(&file)), before, "a refused kernel can serve");

    // The right one serves in the same program, which does not change.
    assert_eq!(add(&folder(&kernel, &code, top.join("right").join(name))), (0, String::new()));
    let said = LOGS.lock().unwrap().join("\n");
    assert!(said.contains("gives the results of the basic operations"), "{said}");
    let text = product(&file);
    assert_ne!(known(&text), before, "the kernel is not known:\n{text}");
    // The file names a kernel by its rank only, but no kernel of the project has as many settings as this one.
    let count = |name: &str, text: &str| settings(&Description::read(text, name).unwrap_or_else(|x| panic!("{x}"))).len();
    let others = kernels_of(&kind).into_iter().map(|(name, text, ..)| count(name, text)).max().unwrap_or(0);
    let own = count(name.to_str().unwrap(), &fs::read_to_string(kernel.join("description.toml")).unwrap());
    assert!(others < own, "this test cannot tell its kernel from those of the project any more");
    let chosen = text.lines().filter(|x| x.starts_with("plan.kernel.")).filter_map(|x| x.split("settings ").nth(1)?.split([' ', ',']).next()?.parse().ok());
    assert!(chosen.max().is_some_and(|x: usize| x > others), "the kernel does not serve:\n{text}");
    fs::remove_dir_all(&top).unwrap();
}
