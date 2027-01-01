//! What Trognon knows of a kernel. It all comes from its description (ADR 0061).

use crate::kernel_selection::fastest_plan::fingerprint::fingerprint;
use std::borrow::Cow;
use crate::kernel_selection::kernel_descriptions::{Description, Refused, Values, What, Whole, value};
use crate::kernel_selection::kernel_descriptions::how::How;
use crate::kernel_selection::kernel_descriptions::words::Word;
use crate::kernel_selection::matching::guide::{Gives, Guide, Kernel, Length, Sizes};
use crate::kernel_selection::matching::rules::rules;

/// How many more operations than a kernel a person can use to write the same calculation. A kernel that needs more is not
/// found, and the result stays right (ADR 0060).
pub const MOST: usize = 1000;

/// Every choice of the settings, whatever the sizes are.
pub fn settings(of: &Description) -> Vec<Values> {
    of.settings.iter().fold(vec![Values::new()], |all, (name, values)| {
        all.iter().flat_map(|x| values.iter().map(|&y| x.clone().into_iter().chain([(name.clone(), y)]).collect())).collect()
    })
}

/// A kernel that the hardware can run.
pub struct Compiled {
    pub known: Known,
    pub how: How,
    pub code: Cow<'static, [u8]>,
    /// The same code, compiled so that something can come after it. None when its author does not give it.
    pub joined: Option<Cow<'static, [u8]>>,
    /// Every choice of its settings, whatever the sizes are.
    pub settings: Vec<Values>,
    /// The bytes that the threads of a group share, for each of these choices.
    pub shared: Vec<u64>,
    /// Another kernel, or another version of it, has another one.
    pub content: String,
}

impl Compiled {
    /// `name` is that of the folder of the kernel.
    pub fn new(name: &str, description: &str, code: Cow<'static, [u8]>) -> Result<Compiled, Refused> {
        let of = Description::read(description, name)?;
        let how = of.how()?;
        let settings = settings(&of);
        // The size of this memory is in the code, so only the settings change it.
        let shared = |chosen: &Values| {
            let mut known = chosen.clone();
            for count in &of.counts {
                if let [Some(a), Some(b)] = [0, 1].map(|k| value(&count.of[k], &known))
                    && let Some(x) = count.how.of(a, b)
                {
                    known.insert(count.name.clone(), x);
                }
            }
            how.shared_bytes(&known).unwrap_or(u64::MAX)
        };
        let shared = settings.iter().map(shared).collect();
        let content = fingerprint([description.as_bytes(), &code]);
        Ok(Compiled { known: Known::new(of)?, how, code, joined: None, settings, shared, content })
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
            let mut values: Values = of.sizes.iter().filter_map(|x| Some((x.0.clone(), x.1?))).collect();
            values.extend(what.sizes.iter().filter_map(|(name, id)| Some((name.clone(), *sizes.get(id)?))));
            let values = of.accepted(&values).into_iter().next()?;
            Some(what.sizes.iter().map(|(name, id)| (*id, values[name])).collect())
        };
        let only: Values = of.sizes.iter().filter_map(|x| Some((x.0.clone(), x.1?))).collect();
        let length = |x: &Word| match (x, value(x, &only)) {
            (_, Some(x)) => Length::Is(x),
            (Word::Name(name), _) => what.sizes.get(name).map_or(Length::Changes, |x| Length::Of(*x)),
            _ => Length::Changes,
        };
        let results = what.results.iter().map(|x| Gives {
            value: x.value,
            along: x.along.clone(),
            places: x.places.clone(),
            sizes: of.tables[&x.table].sizes.iter().map(length).collect(),
        });
        let times = of.every_count().filter_map(|x| {
            let (size, by) = match (x.how, &x.of) {
                (Whole::Multiply, [Word::Name(size), by] | [by, Word::Name(size)]) => (size, value(by, &only)?),
                _ => return None,
            };
            Some((*what.sizes.get(size.as_str())?, *what.sizes.get(&x.name)?, by))
        });
        call(&Kernel {
            times: times.filter(|x| x.2 > 0).collect(),
            program: &what.program,
            results: results.collect(),
            sizes: of.sizes.iter().filter(|x| x.1.is_none()).map(|x| what.sizes[&x.0]).collect(),
            accepts: &accepts,
        })
    }
}
