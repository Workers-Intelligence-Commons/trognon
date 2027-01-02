//! Which check holds which record. Each record of `docs/adr` has at least one line here.

use crate::{
    Outcome,
    project::Project,
    rules::{built, files, mistakes, names, passages, proofs, versions},
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Script {
    /// Needs no GPU.
    Verify,
    /// Calculates on the GPUs.
    Test,
}

#[derive(Clone, Copy)]
pub enum How {
    Rule(fn(&Project) -> Outcome),
    /// The tests whose names start with these: the folder and the file of the tests, then the test.
    Tests(&'static [&'static str]),
    /// The same, for a part of Trognon that nobody has written yet. They have to fail until it is there.
    #[allow(dead_code)]
    Waits(&'static [&'static str]),
}

pub struct Check {
    pub record: &'static str,
    pub script: Script,
    pub holds: &'static str,
    pub how: How,
}

const fn verify(record: &'static str, holds: &'static str, how: How) -> Check {
    Check { record, script: Script::Verify, holds, how }
}
const fn test(record: &'static str, holds: &'static str, how: How) -> Check {
    Check { record, script: Script::Test, holds, how }
}

pub const LIST: &[Check] = &[
    verify("0001", "every name begins with trognon_", How::Rule(names::every_name_begins_with_trognon)),
    verify("0014", "every file given out is signed", How::Rule(built::every_file_is_signed)),
    verify("0020", "two builds give the same files", How::Rule(built::two_builds_give_the_same_files)),
    verify("0050", "nothing joins the header without the user", How::Rule(names::nothing_joins_the_header_alone)),
    test("0050", "whole models are written with the header and right", How::Tests(&["tests/official::"])),
    verify("0051", "nothing breaks without its version", How::Rule(versions::nothing_breaks_without_its_version)),
    test("0051", "the programs of tests/programs are accepted, right, and mean the same", How::Tests(&["tests/written_programs::"])),
    verify("0052", "the library gives the header and nothing else", How::Rule(built::the_library_gives_the_header)),
    verify("0053", "each mistake is refused where it is", How::Tests(&["crates/user_program/program::", "tests/wrong_programs::"])),
    test("0053", "wrong use gives an error and never stops the software", How::Tests(&["tests/header::wrong_use", "tests/programs::a_place_outside"])),
    test("0053", "the runs that follow a mistake fail with it", How::Tests(&["tests/following::"])),
    test("0054", "what is kept is right, and stays under the limit", How::Tests(&["tests/programs::a_table_that_grows", "tests/programs::a_state", "tests/memory::", "tests/header::a_run_without_room"])),
    test("0054", "nothing piles up from one run to the next", How::Tests(&["tests/memory::runs_that_keep_nothing"])),
    test("0054", "the memory follows what each person said", How::Tests(&["tests/memory::the_memory_follows"])),
    verify("0055", "the library needs only the system", How::Rule(built::the_library_needs_only_the_system)),
    test("0055", "the library works alone in an empty folder", How::Rule(built::the_library_works_alone)),
    verify("0056", "only the reference says how large an error can be", How::Rule(files::no_test_has_a_limit_of_its_own)),
    verify("0056", "the limit accepts what is right and refuses mistakes", How::Tests(&["crates/reference/programs::the_limit", "crates/reference/programs::a_result_that_is_too_large"])),
    verify("0057", "each result has the format that follows from what goes in", How::Tests(&["crates/user_program/program::a_result_has", "crates/user_program/program::reading_a_format"])),
    test("0057", "NVFP4 and rounding are written as maths", How::Tests(&["tests/written_programs::nvfp4_product", "tests/written_programs::rounding_to_8_bits", "tests/written_programs::rounding_to_4_bits"])),
    test("0058", "every basic operation is right", How::Tests(&["tests/base::"])),
    test("0058", "every program is right with the basic operations alone", How::Tests(&["tests/programs::", "tests/random_programs::every_program", "tests/written_programs::"])),
    verify("0060", "equal writings are found, and others are not", How::Tests(&["crates/runtime::kernel_selection::matching::", "tests/recognized::"])),
    test("0060", "a kernel gives the right results wherever it is found", How::Tests(&["tests/placed::"])),
    verify("0062", "the fastest plan that fits is taken", How::Tests(&["tests/choice::"])),
    test("0062", "the choices of a machine are kept only for it", How::Tests(&["tests/header::the_kernels_cache"])),
    test("0062", "the plan taken is the fastest on the GPU", How::Tests(&["tests/fastest::"])),
    verify("0063", "the proofs hold", How::Rule(proofs::the_proofs_hold)),
    verify("0063", "right plans are accepted and wrong ones refused", How::Tests(&["tests/plans::"])),
    test("0063", "after a refused plan, the result is right", How::Tests(&["tests/random_programs::every_program"])),
    test("0063", "parts that do not need each other run together, and only they do", How::Tests(&["tests/together::"])),
    test("0064", "programs that are absurdly long are right, and no piece is longer than the limit", How::Tests(&["tests/long::"])),
    verify("0064", "the limit comes from the machine", How::Tests(&["crates/runtime::hardware::screen::"])),
    verify("0065", "the proofs take nothing new for true", How::Rule(proofs::nothing_more_is_assumed)),
    verify("0065", "the reference gives known values", How::Tests(&["crates/reference/numbers::", "crates/reference/special::", "crates/reference/programs::"])),
    verify("0065", "a mistake in what is proved is seen by the proof", How::Rule(mistakes::the_proof_sees_each_mistake)),
    verify("0065", "a mistake in the rest of the reference is seen by its tests", How::Rule(mistakes::the_tests_see_each_mistake)),
    verify("0065", "the reference uses only the program", How::Rule(files::the_reference_uses_only_the_program)),
    verify("0067", "each language is in its place", How::Rule(files::each_language_is_in_its_place)),
    test("0069", "software gives its own kernels, and wrong ones are refused", How::Tests(&["tests/given_kernels::"])),
    verify("0070", "every record has a check", How::Rule(every_record_has_a_check)),
    verify("0071", "there is one archive for each system, and its name says which", How::Rule(built::an_archive_for_each_system)),
    verify("0073", "both parts of a description agree, and the solver speaks for every size", How::Tests(&["tests/descriptions::", "tests/solved::"])),
    test("0073", "every kernel passes its tests, and mistakes are refused", How::Tests(&["tests/kernels::"])),
    verify("0074", "a run is always in a state that has a name, whatever the hardware answers", How::Tests(&["tests/states::"])),
    verify("0074", "what decides does not act by itself", How::Rule(files::what_decides_does_not_act)),
    verify("0074", "a passage that is not written does not compile", How::Rule(passages::the_others_do_not_compile)),
    verify("0075", "no kernel is named outside its folder", How::Rule(files::no_kernel_is_named_outside_its_folder)),
    test("0075", "a new folder is enough to add a kernel", How::Rule(built::a_new_folder_is_enough)),
    verify("0076", "only two places open the code of a kernel", How::Rule(files::only_two_places_open_the_code_of_a_kernel)),
    verify("0076", "each part of the library uses only the parts it can", How::Rule(files::each_part_uses_only_some_others)),
    verify("0076", "each piece is sent as its author compiled it", How::Tests(&["tests/alike::the_code", "crates/runtime::hardware::vulkan::join::"])),
    verify("0076", "two kernels with one description are treated alike", How::Tests(&["tests/alike::only_the_times"])),
];

/// The records with nothing to check: a promise between people, questions, and what another record replaced.
const NOTHING_TO_CHECK: &[&str] = &["0019", "0021", "0045", "0059", "0061", "0066", "0068", "0072"];

fn every_record_has_a_check(project: &Project) -> Outcome {
    let records: Vec<_> = project.under(&["docs/adr/0"]).filter_map(|x| x.strip_prefix("docs/adr/")?.get(..4)).collect();
    let is_known = |x: &str| NOTHING_TO_CHECK.contains(&x) || LIST.iter().any(|y| y.record == x);
    let without = records.iter().filter(|x| !is_known(x)).map(|x| format!("no check holds the record {x}"));
    let gone = LIST.iter().map(|x| x.record).chain(NOTHING_TO_CHECK.iter().copied()).filter(|x| !records.contains(x)).map(|x| format!("there is no record {x}"));
    Outcome::of(without.chain(gone).collect())
}
