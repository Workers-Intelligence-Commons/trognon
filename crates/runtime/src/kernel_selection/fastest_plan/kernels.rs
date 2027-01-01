//! What Trognon knows of a kernel. It all comes from its description (ADR 0061).

use crate::kernel_selection::fastest_plan::fingerprint::fingerprint;
use std::borrow::Cow;
use crate::kernel_selection::kernel_descriptions::{Description, Values, What, sizes::size};
use crate::kernel_selection::matching::guide::{Gives, Guide, Kernel, Length, Sizes};
use crate::kernel_selection::matching::rules::rules;
use crate::kernel_selection::trees::{Node, Refused, Tree};

/// How many more operations than a kernel a person can use to write the same calculation. A kernel that needs more is not
/// found, and the result stays right (ADR 0060).
pub const MOST: usize = 1000;

/// A kernel that the hardware can run.
pub struct Compiled {
    pub known: Known,
    pub code: Cow<'static, [u8]>,
    /// The same code, compiled so that something can come after it. None when its author does not give it.
    pub joined: Option<Cow<'static, [u8]>>,
    /// Every choice of its settings, whatever the sizes are.
    pub settings: Vec<Values>,
    /// Another kernel, or another version of it, has another one.
    pub content: String,
}

impl Compiled {
    /// `name` is that of the folder of the kernel.
    pub fn new(name: &str, description: &str, code: Cow<'static, [u8]>) -> Result<Compiled, Refused> {
        let of = Description::read(description, name)?;
        let settings = of.choices();
        let content = fingerprint([name.as_bytes(), description.as_bytes(), &code]);
        Ok(Compiled { known: Known::new(of)?, code, joined: None, settings, content })
    }
    /// The same kernel, with the code to which something can be joined.
    pub fn with_joined(mut self, code: Option<Cow<'static, [u8]>>) -> Compiled {
        if let Some(code) = &code {
            self.content = fingerprint([self.content.as_bytes(), code]);
        }
        self.joined = code;
        self
    }
}

pub struct Known {
    pub of: Description,
    pub what: What,
    pub guides: Vec<Guide>,
}

impl Known {
    pub fn new(of: Description) -> Result<Known, Refused> {
        let what = of.what(u32::MAX)?;
        let mut known = Known { of, what, guides: vec![] };
        known.guides = known.with(|x| Guide::all(x, &rules()));
        Ok(known)
    }

    /// Calls this with the kernel as the search wants it.
    pub fn with<T>(&self, call: impl FnOnce(&Kernel) -> T) -> T {
        let (of, what) = (&self.of, &self.what);
        let accepts = |sizes: &Sizes| {
            let given = || what.sizes.iter().filter_map(|(name, id)| Some((name.clone(), *sizes.get(id)?)));
            let values = of.choices().into_iter().map(|x| x.into_iter().chain(given()).collect::<Values>()).find(|x| !of.refuses(x))?;
            let value = |name: &String| values.get(name).copied().or_else(|| of.calculated.iter().find(|x| x.to_string() == *name).and_then(|x| size(x, &values).ok()));
            Some(what.sizes.iter().filter_map(|(name, id)| Some((*id, value(name)?))).collect())
        };
        let length = |x: &Tree| match x.node {
            Node::Number(x) => Length::Is(x as u64),
            _ => what.sizes.get(&x.to_string()).map_or(Length::Changes, |x| Length::Of(*x)),
        };
        let results = what.results.iter().map(|x| Gives {
            value: x.value,
            along: x.along.clone(),
            places: x.places.clone(),
            sizes: of.tables[&x.table].sizes.iter().map(length).collect(),
        });
        let times = of.calculated.iter().filter_map(|x| {
            let Some(("*", [a, b])) = x.call() else { return None };
            let (size, by) = match (&a.node, &b.node) {
                (Node::Name(size), Node::Number(by)) | (Node::Number(by), Node::Name(size)) => (size, *by as u64),
                _ => return None,
            };
            Some((*what.sizes.get(size)?, *what.sizes.get(&x.to_string())?, by))
        });
        call(&Kernel {
            times: times.filter(|x| x.2 > 0).collect(),
            program: &what.program,
            results: results.collect(),
            sizes: of.sizes.iter().map(|x| what.sizes[x]).collect(),
            lengths: of.sizes.iter().filter(|x| of.is_only_a_length(x)).map(|x| what.sizes[x]).collect(),
            accepts: &accepts,
        })
    }
}
