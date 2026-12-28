//! The queue behind the Downloads page.
//!
//! Tasks run one after another: two installations would write the same shared files. The
//! parallel part is inside one task, where many files download at once. Finished tasks stay
//! listed until the launcher closes or the user clears them.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::content::Change;
use crate::db::now_millis;
use crate::error::{AppError, Result};
use crate::install::engine::{Counters, Phase, Progress};
use crate::install::job::Kind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase", tag = "status", content = "error")]
pub enum State {
    Queued,
    Running,
    Paused,
    Completed,
    Cancelled,
    /// Carries the message shown to the user.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Pause,
    Resume,
    Cancel,
    Retry,
}

impl State {
    /// The state after `action`, or None when the action makes no sense right now.
    pub fn after(&self, action: Action) -> Option<Self> {
        match (self, action) {
            (Self::Queued | Self::Running, Action::Pause) => Some(Self::Paused),
            // Resumed and retried tasks wait their turn instead of jumping the queue.
            (Self::Paused, Action::Resume) => Some(Self::Queued),
            (Self::Queued | Self::Running | Self::Paused, Action::Cancel) => Some(Self::Cancelled),
            (Self::Failed(_) | Self::Cancelled, Action::Retry) => Some(Self::Queued),
            _ => None,
        }
    }

    /// Whether the task still has something to do.
    fn is_open(&self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Paused)
    }
}

/// What the interface shows about one task.
#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: String,
    pub instance_id: String,
    pub name: String,
    pub kind: Kind,
    /// What is installed, such as "Sodium".
    pub subject: Option<String>,
    #[serde(flatten)]
    pub state: State,
    /// A pause or cancel was asked for and takes effect in a moment.
    pub stopping: bool,
    #[serde(flatten)]
    pub counters: Counters,
    /// None until there is enough to measure.
    pub bytes_per_second: Option<u64>,
    pub seconds_left: Option<u64>,
    /// The result in one sentence, once it is done.
    pub note: Option<String>,
    pub finished_at: Option<i64>,
}

struct Job {
    id: String,
    instance_id: String,
    name: String,
    kind: Kind,
    subject: Option<String>,
    change: Option<Change>,
    state: State,
    /// The state to take once the running work has stopped.
    then: Option<State>,
    progress: Arc<Progress>,
    stop: CancellationToken,
    speed: Speed,
    note: Option<String>,
    finished_at: Option<i64>,
}

impl Job {
    fn task(&self) -> Task {
        let counters = self.progress.read();
        let running = self.state == State::Running && counters.phase == Phase::Downloading;
        let bytes_per_second = self.speed.value().filter(|_| running);
        let left = counters
            .total_bytes
            .map(|total| total.saturating_sub(counters.received_bytes));
        Task {
            id: self.id.clone(),
            instance_id: self.instance_id.clone(),
            name: self.name.clone(),
            kind: self.kind,
            subject: self.subject.clone(),
            state: self.state.clone(),
            stopping: self.then.is_some(),
            seconds_left: match (left, bytes_per_second) {
                (Some(left), Some(speed)) if speed > 0 => Some(left.div_ceil(speed)),
                _ => None,
            },
            bytes_per_second,
            counters,
            note: self.note.clone(),
            finished_at: self.finished_at,
        }
    }

    /// Puts the task back in the queue with fresh counters.
    fn renew(&mut self) {
        self.state = State::Queued;
        self.progress = Arc::default();
        self.stop = CancellationToken::new();
        self.speed = Speed::default();
        self.note = None;
        self.finished_at = None;
    }
}

/// The average over the last few seconds of bytes that really arrived.
#[derive(Default)]
struct Speed(VecDeque<(Instant, u64)>);

impl Speed {
    const WINDOW: Duration = Duration::from_secs(5);

    fn add(&mut self, at: Instant, bytes: u64) {
        self.0.push_back((at, bytes));
        while self.0.len() > 2 && at.duration_since(self.0[0].0) > Self::WINDOW {
            self.0.pop_front();
        }
    }

    fn value(&self) -> Option<u64> {
        let (first, last) = (self.0.front()?, self.0.back()?);
        let time = last.0.duration_since(first.0);
        // Less than this is mostly noise.
        (time >= Duration::from_millis(700))
            .then(|| ((last.1 - first.1) as f64 / time.as_secs_f64()) as u64)
    }
}

/// Does the work of one task and returns a sentence about the result.
type Runner = dyn Fn(&str, Kind, Option<&Change>, &Arc<Progress>, &CancellationToken) -> Result<String>
    + Send
    + Sync;
/// Called with the whole list whenever something changed.
type Listener = dyn Fn(Vec<Task>) + Send + Sync;

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    worker_runs: bool,
    last_id: u64,
}

#[derive(Clone)]
pub struct Manager {
    queue: Arc<Mutex<Queue>>,
    runner: Arc<Runner>,
    listener: Arc<Listener>,
}

/// How often the interface hears about progress.
const TICK: Duration = Duration::from_millis(250);

impl Manager {
    pub fn new(runner: Arc<Runner>, listener: Arc<Listener>) -> Self {
        Self {
            queue: Arc::default(),
            runner,
            listener,
        }
    }

    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn list(&self) -> Vec<Task> {
        self.queue().jobs.iter().map(Job::task).collect()
    }

    fn changed(&self) {
        (self.listener)(self.list());
    }

    /// The kind of work that is open for an instance, if any.
    pub fn open_kind(&self, instance_id: &str) -> Option<Kind> {
        let queue = self.queue();
        let mut open = queue.jobs.iter().filter(|job| job.state.is_open());
        open.find(|job| job.instance_id == instance_id)
            .map(|job| job.kind)
    }

    /// Adds a task. Each instance has at most one, so an older finished one is replaced.
    pub fn add(&self, instance_id: &str, name: &str, kind: Kind) -> Result<()> {
        self.push(instance_id, name, kind, None, None)
    }

    /// Adds a change of the mods or packs. Several of them can wait for one instance.
    pub fn add_change(
        &self,
        instance_id: &str,
        name: &str,
        subject: Option<String>,
        change: Change,
    ) -> Result<()> {
        self.push(instance_id, name, Kind::Content, subject, Some(change))
    }

    fn push(
        &self,
        instance_id: &str,
        name: &str,
        kind: Kind,
        subject: Option<String>,
        change: Option<Change>,
    ) -> Result<()> {
        {
            let mut queue = self.queue();
            // Different changes of the mods don't replace each other.
            let same = |job: &Job| {
                job.instance_id == instance_id
                    && (kind != Kind::Content || job.kind != kind || job.change == change)
            };
            if queue
                .jobs
                .iter()
                .any(|job| same(job) && job.state.is_open())
            {
                return Err(AppError::Busy(format!(
                    "{name} already has a task on the Downloads page."
                )));
            }
            queue
                .jobs
                .retain(|job| !same(job) || kind == Kind::Content && job.kind != kind);
            queue.last_id += 1;
            let id = queue.last_id.to_string();
            queue.jobs.push(Job {
                id,
                instance_id: instance_id.to_owned(),
                name: name.to_owned(),
                kind,
                subject,
                change,
                state: State::Queued,
                then: None,
                progress: Arc::default(),
                stop: CancellationToken::new(),
                speed: Speed::default(),
                note: None,
                finished_at: None,
            });
        }
        self.wake();
        Ok(())
    }

    pub fn act(&self, id: &str, action: Action) -> Result<()> {
        {
            let mut queue = self.queue();
            let Some(at) = queue.jobs.iter().position(|job| job.id == id) else {
                return Err(AppError::NotFound("That task is gone.".to_owned()));
            };
            let job = &mut queue.jobs[at];
            let next = job.state.after(action).filter(|_| job.then.is_none());
            let Some(next) = next else {
                return Err(AppError::Busy(
                    "That isn't possible in the current state of the task.".to_owned(),
                ));
            };
            if job.state == State::Running {
                job.then = Some(next);
                job.stop.cancel();
            } else if next == State::Queued {
                let mut job = queue.jobs.remove(at);
                job.renew();
                queue.jobs.push(job);
            } else {
                if !next.is_open() {
                    job.finished_at = Some(now_millis());
                }
                job.state = next;
            }
        }
        self.wake();
        Ok(())
    }

    /// Forgets finished tasks.
    pub fn clear(&self) {
        self.queue().jobs.retain(|job| job.state.is_open());
        self.changed();
    }

    /// Starts the worker if it isn't running. It ends when the queue is empty.
    fn wake(&self) {
        let start = {
            let mut queue = self.queue();
            let waiting = queue.jobs.iter().any(|job| job.state == State::Queued);
            let start = waiting && !queue.worker_runs;
            queue.worker_runs |= start;
            start
        };
        self.changed();
        if start {
            let manager = self.clone();
            std::thread::spawn(move || while manager.run_next() {});
        }
    }

    fn run_next(&self) -> bool {
        let (id, instance_id, kind, change, progress, stop) = {
            let mut queue = self.queue();
            let next = queue.jobs.iter_mut().find(|job| job.state == State::Queued);
            let Some(job) = next else {
                queue.worker_runs = false;
                return false;
            };
            job.state = State::Running;
            (
                job.id.clone(),
                job.instance_id.clone(),
                job.kind,
                job.change.clone(),
                job.progress.clone(),
                job.stop.clone(),
            )
        };
        self.changed();
        let (done, waiting) = channel::<()>();
        let result = std::thread::scope(|scope| {
            let (id, progress) = (&id, &progress);
            scope.spawn(move || {
                while waiting.recv_timeout(TICK) == Err(RecvTimeoutError::Timeout) {
                    if let Some(job) = self.queue().jobs.iter_mut().find(|job| job.id == *id) {
                        job.speed.add(Instant::now(), progress.network());
                    }
                    self.changed();
                }
            });
            // One broken task must not take the queue down with it.
            let run = || (self.runner)(&instance_id, kind, change.as_ref(), progress, &stop);
            let result = catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| {
                Err(AppError::Install(
                    "Something went wrong inside the launcher. Its log file has the details."
                        .to_owned(),
                ))
            });
            drop(done);
            result
        });
        if let Some(job) = self.queue().jobs.iter_mut().find(|job| job.id == id) {
            let then = job.then.take();
            job.state = match result {
                // It can finish in the moment before the stop reaches it.
                Ok(note) => {
                    job.note = Some(note);
                    State::Completed
                }
                Err(AppError::Cancelled) => then.unwrap_or(State::Cancelled),
                Err(error) => State::Failed(error.to_string()),
            };
            if !job.state.is_open() {
                job.finished_at = Some(now_millis());
            }
        }
        self.changed();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_follow_the_task_life_cycle() {
        let failed = State::Failed("disk full".into());
        assert_eq!(State::Running.after(Action::Pause), Some(State::Paused));
        assert_eq!(State::Paused.after(Action::Resume), Some(State::Queued));
        assert_eq!(State::Running.after(Action::Cancel), Some(State::Cancelled));
        assert_eq!(failed.after(Action::Retry), Some(State::Queued));
        assert_eq!(State::Completed.after(Action::Cancel), None);
        assert_eq!(State::Running.after(Action::Retry), None);
        assert_eq!(State::Paused.after(Action::Pause), None);
    }

    /// Runs until it is stopped, unless the instance is called "quick", "broken" or "panic".
    fn manager() -> Manager {
        Manager::new(
            Arc::new(|id, _, _, progress, stop| {
                progress.begin(Phase::Downloading, 10, 1000);
                match id {
                    "quick" => return Ok("Ready.".into()),
                    "broken" => return Err(AppError::Network("no network".into())),
                    "panic" => panic!("test"),
                    _ => {}
                }
                while !stop.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(AppError::Cancelled)
            }),
            Arc::new(|_| {}),
        )
    }

    fn state(manager: &Manager, name: &str) -> State {
        let list = manager.list();
        let task = list.iter().find(|task| task.name == name);
        task.expect("listed").state.clone()
    }

    fn wait(manager: &Manager, name: &str, expected: &State) {
        let end = Instant::now() + Duration::from_secs(5);
        while state(manager, name) != *expected {
            assert!(Instant::now() < end, "{name}: {:?}", state(manager, name));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn act(manager: &Manager, name: &str, action: Action) -> Result<()> {
        let list = manager.list();
        let id = &list.iter().find(|task| task.name == name).unwrap().id;
        manager.act(id, action)
    }

    #[test]
    fn tasks_run_one_after_another() {
        let manager = manager();
        for name in ["one", "two", "quick"] {
            manager.add(name, name, Kind::Install).unwrap();
        }
        wait(&manager, "one", &State::Running);
        assert_eq!(state(&manager, "two"), State::Queued);
        assert!(manager.add("one", "one", Kind::Check).is_err(), "one each");
        assert_eq!(manager.open_kind("one"), Some(Kind::Install));

        act(&manager, "one", Action::Cancel).unwrap();
        wait(&manager, "one", &State::Cancelled);
        wait(&manager, "two", &State::Running);
        act(&manager, "two", Action::Pause).unwrap();
        wait(&manager, "two", &State::Paused);
        wait(&manager, "quick", &State::Completed);
        assert_eq!(manager.open_kind("quick"), None);
        assert_eq!(manager.open_kind("two"), Some(Kind::Install));

        act(&manager, "two", Action::Resume).unwrap();
        wait(&manager, "two", &State::Running);
        assert!(act(&manager, "two", Action::Retry).is_err());
        act(&manager, "two", Action::Cancel).unwrap();
        wait(&manager, "two", &State::Cancelled);
        manager.clear();
        assert!(manager.list().is_empty());
    }

    #[test]
    fn changes_of_one_instance_wait_behind_each_other() {
        let manager = manager();
        let change = |file: &str| Change::Update {
            files: vec![file.to_owned()],
        };
        let add = |file| manager.add_change("one", "one", None, change(file));
        add("a").unwrap();
        add("b").unwrap();
        assert!(add("a").is_err(), "the same twice");
        assert!(manager.add("one", "one", Kind::Repair).is_err());
        assert_eq!(manager.list().len(), 2);
        for task in manager.list().iter().rev() {
            manager.act(&task.id, Action::Cancel).unwrap();
        }
        wait(&manager, "one", &State::Cancelled);
        manager.add("one", "one", Kind::Install).unwrap();
        assert!(add("a").is_err(), "not during an installation");
        assert_eq!(manager.list().len(), 1);
        act(&manager, "one", Action::Cancel).unwrap();
    }

    #[test]
    fn a_waiting_task_can_be_cancelled_before_it_starts() {
        let manager = manager();
        manager.add("one", "one", Kind::Install).unwrap();
        manager.add("two", "two", Kind::Install).unwrap();
        wait(&manager, "one", &State::Running);
        act(&manager, "two", Action::Cancel).unwrap();
        assert_eq!(state(&manager, "two"), State::Cancelled);
        act(&manager, "two", Action::Retry).unwrap();
        assert_eq!(state(&manager, "two"), State::Queued);
        act(&manager, "two", Action::Cancel).unwrap();
        act(&manager, "one", Action::Cancel).unwrap();
        wait(&manager, "one", &State::Cancelled);
    }

    #[test]
    fn failures_keep_their_message_and_the_queue_goes_on() {
        let manager = manager();
        for name in ["broken", "panic", "quick"] {
            manager.add(name, name, Kind::Install).unwrap();
        }
        wait(&manager, "quick", &State::Completed);
        assert_eq!(
            state(&manager, "broken"),
            State::Failed("no network".into())
        );
        assert!(matches!(state(&manager, "panic"), State::Failed(_)));
        // Starting again replaces the failed task.
        manager.add("broken", "broken", Kind::Repair).unwrap();
        assert_eq!(manager.list().len(), 3);
    }

    #[test]
    fn speed_is_measured_over_the_last_seconds() {
        let mut speed = Speed::default();
        let start = Instant::now();
        speed.add(start, 0);
        assert_eq!(speed.value(), None);
        let mut bytes = 0;
        for second in 1..=20 {
            bytes += if second < 10 { 100 } else { 1000 };
            speed.add(start + Duration::from_secs(second), bytes);
        }
        assert_eq!(speed.value(), Some(1000));
    }

    #[test]
    fn serializes_the_way_the_frontend_expects() {
        let manager = manager();
        manager.add("broken", "broken", Kind::Install).unwrap();
        wait(&manager, "broken", &State::Failed("no network".into()));
        let json = serde_json::to_value(&manager.list()[0]).unwrap();
        assert_eq!(json["status"], "failed");
        assert_eq!(json["error"], "no network");
        assert_eq!(json["kind"], "install");
        assert_eq!(json["phase"], "downloading");
        assert_eq!(json["files_total"], 10);
        assert_eq!(json["total_bytes"], 1000);
    }
}
