//! Frost Hooks: other code may take part in something that the engine does, without owning it.
//!
//! The engine calls an operation through [`Hooks::call`]. Each hook gets the arguments, which it may change, and the
//! rest of the way to the operation: it may go on, go on and change the result, or not go on at all.
//! Nothing here knows about Java. What Java mods hook arrives through Frost Alloy, in batches.

/// The rest of the way: the hooks after this one, and the operation itself.
pub type Rest<'a, A, R> = &'a mut dyn FnMut(&mut A) -> R;
type Run<A, R> = Box<dyn Fn(&mut A, Rest<A, R>) -> R + Send>;

struct Hook<A, R> {
    owner: String,
    priority: i32,
    /// It never goes on.
    replaces: bool,
    run: Run<A, R>,
}

/// Everything that takes part in one operation, in the order in which it runs.
pub struct Hooks<A, R>(Vec<Hook<A, R>>);

impl<A, R> Default for Hooks<A, R> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<A, R> Hooks<A, R> {
    fn add(&mut self, owner: &str, priority: i32, replaces: bool, run: Run<A, R>) {
        self.0.push(Hook { owner: owner.to_owned(), priority, replaces, run });
        self.sort();
    }

    /// The highest priority is the first to see the arguments and the last to see the result. The names decide between
    /// equal ones, so that the order does not depend on who was loaded first.
    fn sort(&mut self) {
        self.0.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.owner.cmp(&b.owner)));
    }

    /// Full control: `run` calls the rest once, several times or never.
    pub fn around(&mut self, owner: &str, priority: i32, run: impl Fn(&mut A, Rest<A, R>) -> R + Send + 'static) {
        self.add(owner, priority, false, Box::new(run));
    }

    /// May change the arguments. If it gives a result, the operation is cancelled and this is what comes out of it.
    pub fn before(&mut self, owner: &str, priority: i32, run: impl Fn(&mut A) -> Option<R> + Send + 'static) {
        self.around(owner, priority, move |args, rest| run(args).unwrap_or_else(|| rest(args)));
    }

    /// May change the result.
    pub fn after(&mut self, owner: &str, priority: i32, run: impl Fn(&A, &mut R) + Send + 'static) {
        self.around(owner, priority, move |args, rest| {
            let mut result = rest(args);
            run(args, &mut result);
            result
        });
    }

    /// Does something else instead of the operation. Hooks with a lower priority do not run any more, see
    /// [`Self::conflicts`].
    pub fn replace(&mut self, owner: &str, priority: i32, run: impl Fn(&mut A) -> R + Send + 'static) {
        self.add(owner, priority, true, Box::new(move |args, _| run(args)));
    }

    pub fn remove(&mut self, owner: &str) {
        self.0.retain(|h| h.owner != owner);
    }

    /// For compatibility: moves the hooks of one owner, who does not know about the others.
    pub fn move_to(&mut self, owner: &str, priority: i32) {
        self.0.iter_mut().filter(|h| h.owner == owner).for_each(|h| h.priority = priority);
        self.sort();
    }

    /// Who keeps whom from running.
    pub fn conflicts(&self) -> Vec<(&str, &str)> {
        let Some(first) = self.0.iter().position(|h| h.replaces) else { return Vec::new() };
        let owner = self.0[first].owner.as_str();
        self.0[first + 1..].iter().filter(|h| h.owner != owner).map(|h| (owner, h.owner.as_str())).collect()
    }

    /// Without hooks this costs one comparison.
    #[inline]
    pub fn call(&self, args: &mut A, mut operation: impl FnMut(&mut A) -> R) -> R {
        if self.0.is_empty() { operation(args) } else { chain(&self.0, args, &mut operation) }
    }
}

fn chain<A, R>(hooks: &[Hook<A, R>], args: &mut A, operation: Rest<A, R>) -> R {
    match hooks.split_first() {
        Some((hook, others)) => (hook.run)(args, &mut |args| chain(others, args, operation)),
        None => operation(args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_change_arguments_and_results_in_a_fixed_order() {
        let build = |turned: bool| {
            let mut hooks = Hooks::<i32, String>::default();
            let mut adds: Vec<fn(&mut Hooks<i32, String>)> = vec![
                |h| {
                    h.before("b", 0, |n| {
                        *n *= 10;
                        None
                    })
                },
                |h| {
                    h.before("a", 0, |n| {
                        *n += 1;
                        None
                    })
                },
                |h| h.after("late", -5, |n, text| text.push_str(&format!(" late{n}"))),
                |h| h.after("early", 5, |_, text| text.push_str(" early")),
            ];
            if turned {
                adds.reverse();
            }
            adds.iter().for_each(|add| add(&mut hooks));
            hooks
        };
        for turned in [false, true] {
            assert_eq!(build(turned).call(&mut 1, |n| n.to_string()), "20 late20 early");
        }
        let mut hooks = build(false);
        hooks.move_to("b", 1);
        assert_eq!(hooks.call(&mut 1, |n| n.to_string()), "11 late11 early");
        hooks.remove("b");
        assert_eq!(hooks.call(&mut 1, |n| n.to_string()), "2 late2 early");
    }

    #[test]
    fn an_operation_can_be_cancelled_repeated_or_replaced() {
        let mut hooks = Hooks::<u32, u32>::default();
        assert_eq!(hooks.call(&mut 7, |n| *n), 7);
        hooks.before("guard", 10, |n| (*n > 100).then_some(0));
        hooks.around("twice", 5, |n, rest| rest(n) + rest(n));
        assert_eq!((hooks.call(&mut 200, |_| panic!("cancelled")), hooks.call(&mut 7, |n| *n)), (0, 14));
        assert_eq!(hooks.conflicts(), []);
        hooks.replace("other", 7, |n| *n + 1);
        assert_eq!(hooks.call(&mut 7, |_| panic!("replaced")), 8);
        assert_eq!(hooks.conflicts(), [("other", "twice")]);
        // With the order that a compatibility rule gives them, both work.
        hooks.move_to("other", 1);
        assert_eq!((hooks.call(&mut 7, |_| panic!("replaced")), hooks.conflicts().len()), (16, 0));
    }

    /// `cargo test --release -p frost-core-poc -- --ignored --nocapture cost`
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_hooks() {
        use std::hint::black_box;
        const CALLS: u32 = 20_000_000;
        let time = |hooks: &Hooks<u32, u32>| {
            let start = std::time::Instant::now();
            for i in 0..CALLS {
                black_box(hooks.call(&mut black_box(i), |n| n.wrapping_mul(3)));
            }
            start.elapsed().as_secs_f64() * 1e9 / f64::from(CALLS)
        };
        let start = std::time::Instant::now();
        for i in 0..CALLS {
            black_box(black_box(i).wrapping_mul(3));
        }
        let plain = start.elapsed().as_secs_f64() * 1e9 / f64::from(CALLS);
        let mut hooks = Hooks::default();
        let none = time(&hooks);
        hooks.before("one", 0, |_| None);
        println!("ns for a call: {plain:.2} plain, {none:.2} without hooks, {:.2} with one", time(&hooks));
    }
}
