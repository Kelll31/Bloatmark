use crate::{
    channels::{Events, PAIRS, Signal, Worker},
    desktop,
    files::{self, Enrollment, Inputs, io_error, output},
    guard::{self, Identity},
    protocol::{Marker, Result, Role, STAGES, Stage},
    verification::{self, History},
};
use serde_json::json;
use std::fs::File;
use std::io::Write;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BOOT: Duration = Duration::from_secs(300);
const SESSION: Duration = Duration::from_secs(32 * 60);
const POLL: Duration = Duration::from_secs(2);

fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub struct Journal {
    identity: Identity,
    start: Instant,
    phase: &'static str,
    stream: File,
    completed: Vec<&'static str>,
    reader_pid: Option<u32>,
    product: Option<&'static str>,
    baseline: Option<String>,
    candidate: Option<String>,
}

impl Journal {
    fn open(identity: Identity, start: Instant) -> Result<Self> {
        let role = identity.role;
        let dir = output(role);
        files::directory(dir)?;
        let name = match role {
            Role::Operator => {
                files::private_logs()?;
                files::absent(&dir.join("session.json"))?;
                files::absent(&dir.join("session.pending"))?;
                "session.jsonl"
            }
            Role::Reader => "reader.jsonl",
        };
        let stream = files::create(&dir.join(name))?;
        Ok(Self {
            identity,
            start,
            phase: "boot",
            stream,
            completed: vec![],
            reader_pid: None,
            product: None,
            baseline: None,
            candidate: None,
        })
    }

    pub fn role(&self) -> Role {
        self.identity.role
    }

    pub fn note(&mut self, message: impl AsRef<str>) -> Result<()> {
        let record = json!({
            "utc_ms": timestamp(), "elapsed_ms": self.start.elapsed().as_millis(),
            "role": self.role().name(), "pid": std::process::id(),
            "console": self.identity.session, "phase": self.phase, "message": message.as_ref(),
        });
        writeln!(self.stream, "{record}")
            .and_then(|_| self.stream.sync_all())
            .map_err(io_error("flush session journal"))
    }

    fn time_left(&self) -> Result<()> {
        if self.start.elapsed() >= SESSION {
            return Err("guest session time budget exhausted".into());
        }
        Ok(())
    }

    pub fn check(&self, marker: &Marker, inputs: &Inputs) -> Result<()> {
        self.time_left()?;
        self.identity.check(marker)?;
        inputs.check_agent(marker)
    }

    fn wait(&mut self, label: &'static str, mut poll: impl FnMut() -> Result<bool>) -> Result<()> {
        self.note(format!("waiting for {label}"))?;
        let mut last = Instant::now();
        while !poll()? {
            self.time_left()?;
            if last.elapsed().as_secs() >= 15 {
                self.note(format!("waiting for {label}"))?;
                last = Instant::now();
            }
        }
        Ok(())
    }

    fn accept(
        &mut self,
        marker: &Marker,
        inputs: &Inputs,
        history: &mut History,
        stage: Stage,
    ) -> Result<()> {
        self.check(marker, inputs)?;
        history.accept(self.role(), inputs, stage)?;
        self.completed.push(stage.name);
        self.note(format!(
            "{} verified, {} checks passed",
            stage.name, stage.end
        ))
    }

    fn finish(mut self, marker: &Marker, mut result: Result<()>) -> Result<()> {
        if result.is_ok() && !self.completed.iter().copied().eq(STAGES.map(|s| s.name)) {
            result = Err("incomplete verification history".into());
        }
        let message = result
            .as_ref()
            .map(|_| "all six stages verified")
            .unwrap_or_else(|e| e.as_str());
        if let Err(e) = self.note(message) {
            result = Err(e);
        }
        if self.role() == Role::Operator {
            let summary = json!({
                "schema_version": 1, "status": if result.is_ok() { "passed" } else { "failed" },
                "reason": result.as_ref().err(), "phase": self.phase, "stages": self.completed,
                "kind": self.product, "vm_id": marker.vm_id, "owner_id": marker.owner_id,
                "agent_sha256": marker.agent_sha256, "baseline_sha256": self.baseline,
                "candidate_sha256": self.candidate, "console": self.identity.session,
                "operator_pid": std::process::id(), "reader_pid": self.reader_pid,
                "elapsed_ms": self.start.elapsed().as_millis(), "utc_ms": timestamp(),
            });
            drop(self.stream);
            // The final publication is the last operation on the guest. The
            // host can safely collect evidence only after this atomic rename.
            files::commit_summary(summary.to_string().as_bytes())?;
        }
        result
    }
}

fn bootstrap(start: Instant, marker: &Marker) -> Result<(Identity, Vec<String>)> {
    let mut previous = String::new();
    let mut diagnostics = vec![];
    loop {
        let identity = Identity::current().and_then(|id| {
            guard::machine(marker)?;
            Ok(id)
        });
        match identity {
            Ok(id) => return Ok((id, diagnostics)),
            Err(reason) => {
                if start.elapsed() >= BOOT {
                    return Err(format!("unconfirmed guest: {reason}"));
                }
                if previous != reason {
                    diagnostics.push(format!("+{} ms: {reason}", start.elapsed().as_millis()));
                    previous = reason;
                }
            }
        }
        // Never write on an unconfirmed machine. Retry only read-only probes.
        std::thread::sleep(POLL);
    }
}

fn await_desktop(journal: &mut Journal, marker: &Marker) -> Result<()> {
    let mut changed = false;
    let mut previous = String::new();
    let mut heartbeat = Instant::now();
    loop {
        let attempt = (|| {
            journal.identity.environment()?;
            let screen = desktop::inspect()?;
            if !screen.sized() && journal.role() == Role::Operator && !changed {
                guard::machine(marker)?;
                if guard::console(std::process::id())? != journal.identity.session {
                    return Err("interactive session changed before temporary mode".into());
                }
                journal.note(format!(
                    "{}; testing temporary 1920x1080",
                    screen.describe()
                ))?;
                desktop::temporary_mode()?;
                changed = true;
                return Err("waiting for temporary mode to settle".into());
            }
            journal.identity.check(marker)?;
            journal.note(format!(
                "{} verified, production lab guard passed",
                screen.describe()
            ))
        })();
        match attempt {
            Ok(()) => return Ok(()),
            Err(reason) => {
                if journal.start.elapsed() >= BOOT {
                    return Err(format!("interactive desktop timeout: {reason}"));
                }
                if reason != previous || heartbeat.elapsed().as_secs() >= 15 {
                    journal.note(format!("waiting after OOBE: {reason}"))?;
                    previous = reason;
                    heartbeat = Instant::now();
                }
            }
        }
        std::thread::sleep(POLL);
    }
}

fn reader(journal: &mut Journal, marker: &Marker, inputs: &Inputs) -> Result<()> {
    // The operator binds events to the child PID returned by secondary logon.
    // A very fast fresh profile can finish initializing before that API returns.
    let start = Instant::now();
    let events = loop {
        match Events::open(marker) {
            Ok(events) => break events,
            Err(e) if start.elapsed().as_secs() >= 15 => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    };
    journal.check(marker, inputs)?;
    journal.note("reader ready on the interactive desktop")?;
    events.send(Signal::Ready)?;
    let mut history = History::default();
    for (pair, (request, reply)) in STAGES.as_chunks::<2>().0.iter().zip(PAIRS) {
        let (admin, stage) = (pair[0], pair[1]);
        journal.phase = admin.name;
        journal.wait(admin.name, || events.requested(request))?;
        journal.accept(marker, inputs, &mut history, admin)?;
        journal.phase = stage.name;
        verification::invoke(journal, marker, inputs, stage)?;
        journal.accept(marker, inputs, &mut history, stage)?;
        events.send(reply)?;
    }
    Ok(())
}

fn control(journal: &mut Journal, marker: &Marker, inputs: &Inputs, worker: &Worker) -> Result<()> {
    journal.reader_pid = Some(worker.pid);
    journal.note(format!(
        "single reader pid {} started, credential file consumed",
        worker.pid
    ))?;
    journal.wait("standard desktop", || worker.replied(Signal::Ready))?;
    journal.phase = "settling";
    journal.note("both profiles loaded, allowing 30 seconds for first-logon services")?;
    if let Some(code) = worker.exit(30_000)? {
        return Err(format!("reader exited while settling ({code})"));
    }
    let mut history = History::default();
    for (pair, (request, reply)) in STAGES.as_chunks::<2>().0.iter().zip(PAIRS) {
        let (admin, stage) = (pair[0], pair[1]);
        if worker.exit(0)?.is_some() || guard::console(worker.pid)? != journal.identity.session {
            return Err("reader left the interactive session".into());
        }
        journal.phase = admin.name;
        verification::invoke(journal, marker, inputs, admin)?;
        journal.accept(marker, inputs, &mut history, admin)?;
        journal.phase = stage.name;
        verification::unused(stage)?;
        journal.note(format!(
            "authorizing {} for reader pid {}",
            stage.name, worker.pid
        ))?;
        worker.events.send(request)?;
        journal.wait(stage.name, || worker.replied(reply))?;
        journal.accept(marker, inputs, &mut history, stage)?;
    }
    if worker.exit(15_000)? != Some(0) {
        return Err("reader did not exit successfully".into());
    }
    journal.note("single standard reader exited successfully")?;
    Ok(())
}

fn operator(journal: &mut Journal, marker: &Marker, inputs: &Inputs) -> Result<()> {
    files::directory(output(Role::Reader))?;
    verification::fresh()?;
    journal.check(marker, inputs)?;
    journal.phase = "reader_access";
    journal.note("checking temporary GUI access for the local BmReader on WinSta0/Default")?;
    let identity = journal.identity;
    let result = crate::access::with_reader(&identity, marker, inputs, |access| {
        journal.phase = "reader_logon";
        journal.check(marker, inputs)?;
        journal.note("GUI access ready, starting a single standard profile via secondary logon")?;
        let worker = Worker::start(&identity, marker, access)?;
        let result = control(journal, marker, inputs, &worker);
        if result.is_err() {
            let _ = worker.events.send(Signal::Cancel);
            let status = worker.exit(30_000);
            let _ = journal.note(format!("reader cancellation status {status:?}"));
        }
        result
    });
    if result.is_ok() {
        journal.note("temporary GUI access released and verified")?;
    }
    result
}

fn execute(journal: &mut Journal, marker: &Marker, diagnostics: Vec<String>) -> Result<()> {
    for entry in diagnostics {
        journal.note(entry)?;
    }
    journal.note(format!(
        "confirmed Hyper-V KVP VM {}, offline Windows 11 x64, 4 vCPU, 8 GiB, local account and token",
        marker.vm_id
    ))?;
    journal.phase = "desktop";
    await_desktop(journal, marker)?;
    journal.phase = "inputs";
    let inputs = Inputs::open(marker)?;
    journal.product = Some(inputs.kind.name());
    journal.baseline = Some(inputs.job.baseline_sha256.clone());
    journal.candidate = Some(inputs.job.candidate_sha256.clone());
    journal.note(format!(
        "{} verifier and MSI inputs pinned by SHA-256",
        inputs.kind.name()
    ))?;
    match journal.role() {
        Role::Operator => operator(journal, marker, &inputs),
        Role::Reader => reader(journal, marker, &inputs),
    }
}

pub fn run() -> Result<()> {
    let start = Instant::now();
    let enrollment = Enrollment::open()?;
    let marker = &enrollment.marker;
    let (identity, diagnostics) = bootstrap(start, marker)?;
    let mut journal = Journal::open(identity, start)?;
    let result = execute(&mut journal, marker, diagnostics);
    journal.finish(marker, result)
}
