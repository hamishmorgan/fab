//! `fab`: the command-line interface that controls the fab. Each command prints JSON.

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use fab::github::{GitHub, Repositories};
use fab::layout::{self, Layout};
use fab::sandbox::Sandbox;
use fab::{
    Store, decision, event, objective, project, routine, run, session, status, summary, task, tick,
    wait,
};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Controls the fab. Each command prints JSON.")]
struct Cli {
    /// The store. The default is store.db in $FAB_HOME, or in ~/.local/share/fab.
    #[arg(long, env = "FAB_STORE", global = true)]
    store: Option<PathBuf>,
    /// Who runs the command, for example `owner`. Each change records it. A change needs it, and
    /// has no default, so that no caller is the owner by accident.
    #[arg(long, env = "FAB_ACTOR", global = true)]
    actor: Option<String>,
    /// Only read the store, and refuse each command that changes it. The sandbox of a builder
    /// sets it.
    #[arg(long, env = "FAB_READ_ONLY", global = true, value_parser = clap::builder::BoolishValueParser::new())]
    read_only: bool,
    #[command(subcommand)]
    command: Command,
}

/// The error of a change in a read-only fab.
const READ_ONLY: &str = "the store is read-only: this fab only reads it. A builder adds tasks \
through $FAB_OUT/tasks.json, and asks the owner through $FAB_OUT/decision.json";

impl Command {
    /// The command changes the store.
    fn changes(&self) -> bool {
        match self {
            Command::Task(command) => {
                !matches!(command, TaskCommand::List { .. } | TaskCommand::Show { .. })
            }
            Command::Project(command) => {
                !matches!(command, ProjectCommand::List | ProjectCommand::Show { .. })
            }
            Command::Decision(command) => !matches!(
                command,
                DecisionCommand::List { .. } | DecisionCommand::Show { .. }
            ),
            Command::Routine(command) => {
                !matches!(command, RoutineCommand::List | RoutineCommand::Show { .. })
            }
            Command::Objective(command) => !matches!(
                command,
                ObjectiveCommand::List | ObjectiveCommand::Show { .. }
            ),
            Command::Run(_) | Command::Events { .. } | Command::Ui { .. } | Command::Status => {
                false
            }
            Command::Tick { .. } | Command::Resume => true,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Add, list, show, order, edit, finish, and drop tasks.
    #[command(subcommand)]
    Task(TaskCommand),
    /// Add, list, and show projects: the repositories that the fab works on.
    #[command(subcommand)]
    Project(ProjectCommand),
    /// List and show the runs of the builders.
    #[command(subcommand)]
    Run(RunCommand),
    /// Ask, list, show, and answer decisions.
    #[command(subcommand)]
    Decision(DecisionCommand),
    /// Add, list, show, stop, and start routines: tasks that the tick adds on a schedule or on an
    /// event.
    #[command(subcommand)]
    Routine(RoutineCommand),
    /// Add, list, show, and retire objectives: states that the fab keeps, which routines assess.
    #[command(subcommand)]
    Objective(ObjectiveCommand),
    /// List events, oldest first.
    Events {
        /// Only events about this record, for example task/1.
        #[arg(long)]
        subject: Option<String>,
        /// Only events with a larger id.
        #[arg(long)]
        after: Option<i64>,
    },
    /// Show whether the loop runs the tick: the time of the end of the last tick, its error if it
    /// failed, whether it is older than ten minutes, until when the tick starts no runs because of
    /// the usage limit, and the newest state of each usage limit of the subscription, as the runs
    /// that ended last read it from the agent. Also show what waits for the owner, and what happens
    /// now.
    Status,
    /// End the pause at the usage limit now, for example after a change of plan, so that the next
    /// tick starts runs. A later stop at the usage limit pauses the tick again. Prints the event of
    /// the resume.
    Resume,
    /// Run one tick: end the runs that finished, fire the routines that are due, and take the next
    /// step for each open task.
    /// Prints the events of the tick.
    #[command(
        after_help = "The builders need the token of the agent in FAB_OAUTH_TOKEN, or in the line FAB_OAUTH_TOKEN= of ~/.config/fab/env."
    )]
    Tick {
        /// The repository of the fab on GitHub, as owner/name. The tick takes the repository of each
        /// task from its project, and refuses to run when this is not the repository of the
        /// project fab.
        #[arg(long, env = "FAB_REPO")]
        repo: Option<String>,
        /// The GitHub account of the owner, whose review approves a change to a protected path. The
        /// default is the owner of the repository of the fab.
        #[arg(long, env = "FAB_OWNER")]
        owner: Option<String>,
        /// The most builder runs at the same time: any number from 1 up.
        #[arg(
            long,
            env = "FAB_SLOTS",
            default_value_t = 2,
            value_parser = clap::builder::RangedU64ValueParser::<usize>::new().range(1..)
        )]
        slots: usize,
        /// The model of the builders.
        #[arg(long, env = "FAB_BUILD_MODEL", default_value = "claude-opus-5-5")]
        model: String,
        /// The time limit of one run, as for timeout(1).
        #[arg(long, env = "FAB_BUILD_TIMEOUT", default_value = "60m")]
        timeout: String,
    },
    /// Serve web pages about the store and the runs, with forms that take the changes of the other
    /// commands, except `decision ask` and `tick`, as the owner. Prints the URL, and then serves
    /// without end.
    #[command(
        after_help = "The UI removes the token of the agent from the text that it shows, so it needs the token, as the tick does: in FAB_OAUTH_TOKEN, or in the line FAB_OAUTH_TOKEN= of ~/.config/fab/env. To reach the UI from another host, use an SSH tunnel: ssh -L 7070:127.0.0.1:7070 <host>. To use the forms, log in at /login with the user name owner and the key in the file ui-key in $FAB_HOME, which the UI makes."
    )]
    Ui {
        /// The address to listen on. It must be a loopback address.
        #[arg(long, env = "FAB_UI_ADDR", default_value = "127.0.0.1:7070")]
        addr: std::net::SocketAddr,
        /// The repository of the fab on GitHub, as owner/name. The UI does not use it: each link to
        /// a pull request takes the repository of the project of its task. The UI accepts it, so
        /// that a UI that runs the new binary with the arguments of an older one still starts.
        #[arg(long, env = "FAB_REPO")]
        _repo: Option<String>,
    },
}

#[derive(Subcommand)]
enum TaskCommand {
    /// Add an open task.
    Add {
        #[arg(long)]
        title: String,
        /// The goal of the task, and what the agent needs to know.
        #[arg(long, default_value = "")]
        body: String,
        /// The task that this task is part of.
        #[arg(long)]
        parent: Option<i64>,
        /// The name of the project of the task. The default is the project of the parent, or the
        /// fab.
        #[arg(long)]
        project: Option<String>,
        /// The tasks that this task waits for, separated by commas. The tick takes no step for the
        /// task while one of them is open.
        #[arg(long, value_delimiter = ',')]
        after: Vec<i64>,
        /// The tick takes the open tasks with a higher priority first. The default is the priority
        /// of the parent, or 0.
        #[arg(long, allow_negative_numbers = true)]
        priority: Option<i64>,
    },
    /// List tasks, the highest priority first, and the oldest first among tasks of the same
    /// priority.
    List {
        #[arg(long, value_enum, default_value = "open")]
        state: task::States,
    },
    /// Show a task, its decisions, its session, its runs, and the state of its pull request.
    Show { id: i64 },
    /// Give an open task a new priority. The tick takes the open tasks with a higher priority
    /// first.
    Priority {
        id: i64,
        #[arg(allow_negative_numbers = true)]
        priority: i64,
    },
    /// Mark an open task as done: its work happened.
    Done { id: i64 },
    /// Make an open task wait for other tasks.
    Wait {
        id: i64,
        /// The tasks to wait for, separated by commas.
        #[arg(long, value_delimiter = ',', required = true)]
        after: Vec<i64>,
    },
    /// End waits of an open task.
    Unwait {
        id: i64,
        /// The tasks to wait for no longer, separated by commas.
        #[arg(long, value_delimiter = ',', required = true)]
        after: Vec<i64>,
    },
    /// Mark an open task as dropped: nobody needs its work. The tick does not start it. Only the
    /// owner drops a task.
    Drop {
        id: i64,
        /// Why nobody needs the work, for example that another task does it.
        #[arg(long)]
        reason: String,
    },
    /// Give an open task a new title, a new body, or both. Its event keeps the old text.
    Edit {
        id: i64,
        #[arg(long, required_unless_present = "body")]
        title: Option<String>,
        #[arg(long)]
        body: Option<String>,
    },
}

#[derive(Subcommand)]
enum ProjectCommand {
    /// Add a project: one repository, with its own charter and trust record.
    Add {
        /// The name of the project, for example site.
        #[arg(long)]
        name: String,
        /// The repository on GitHub, as owner/name.
        #[arg(long)]
        repository: String,
    },
    /// List the projects, oldest first.
    List,
    /// Show a project.
    Show { name: String },
}

#[derive(Subcommand)]
enum RoutineCommand {
    /// Add an active routine. Give one trigger: --every or --event.
    Add {
        /// The title of each task that the routine adds.
        #[arg(long)]
        title: String,
        /// The body of each task that the routine adds.
        #[arg(long, default_value = "")]
        body: String,
        /// A schedule: fire every this interval, such as 30m, 6h, or 1d. A new schedule fires
        /// in the next tick.
        #[arg(long, value_parser = routine::parse_every, required_unless_present = "event", conflicts_with = "event")]
        every: Option<u64>,
        /// An event trigger: fire once for each new event of this kind, for example pr.merged.
        #[arg(long)]
        event: Option<String>,
    },
    /// List the routines, oldest first.
    List,
    /// Show a routine and the tasks that it added.
    Show { id: i64 },
    /// Stop an active routine: it does not fire until it starts again.
    Stop { id: i64 },
    /// Start a stopped routine again. An event trigger skips the events from while it was stopped.
    Start { id: i64 },
}

#[derive(Subcommand)]
enum ObjectiveCommand {
    /// Add an objective, and a routine that assesses it on a schedule. The tick also assesses it
    /// again when its last assessment added tasks and they are all done or dropped.
    Add {
        #[arg(long)]
        title: String,
        /// The state that the fab keeps, in prose: a state, not a metric or an action.
        #[arg(long)]
        statement: String,
        /// Assess every this interval, such as 1d.
        #[arg(long, value_parser = routine::parse_every)]
        every: u64,
    },
    /// List the objectives, oldest first.
    List,
    /// Show an objective, its routines, its assessments, and the tasks that they added.
    Show { id: i64 },
    /// Retire an objective: stop its routines, and drop their open tasks.
    Retire { id: i64 },
}

#[derive(Subcommand)]
enum RunCommand {
    /// List the runs, oldest first.
    List {
        /// Only the runs of this task.
        #[arg(long)]
        task: Option<i64>,
    },
    /// Show a run: its reason, its times, its exit status, its usage, and its report.
    #[command(
        after_help = "The prompt and the transcript have the token of the agent removed, so fab needs the token, as the tick does: in FAB_OAUTH_TOKEN, or in the line FAB_OAUTH_TOKEN= of ~/.config/fab/env. A read-only fab needs no token, because the view of a builder has none."
    )]
    Show {
        id: i64,
        /// Also give the text of the prompt.
        #[arg(long)]
        prompt: bool,
        /// Also give the text of the transcript.
        #[arg(long)]
        transcript: bool,
    },
}

#[derive(Subcommand)]
enum DecisionCommand {
    /// Ask a question for a task.
    Ask {
        #[arg(long)]
        task: i64,
        #[arg(long)]
        question: String,
        /// One option. Give the flag once for each option.
        #[arg(long = "option")]
        options: Vec<String>,
        #[arg(long = "recommend")]
        recommendation: Option<String>,
    },
    /// List the open decisions, oldest first.
    List {
        /// Also list the decisions that have an answer.
        #[arg(long)]
        all: bool,
    },
    /// Show a decision, who asked it, who answered it, and the newest run of its task that started
    /// before it.
    Show { id: i64 },
    /// Answer an open decision. Only the owner answers a decision.
    Answer { id: i64, answer: String },
}

fn main() {
    if let Err(err) = run(Cli::parse()) {
        eprintln!("fab: {err:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let path = cli.store.map_or_else(default_store, Ok)?;
    if let Command::Ui { addr, .. } = cli.command {
        // The UI does not make the store. It starts when the store has another version, and each
        // page names the fix, because a new build can start before the tick brings the store to
        // its version.
        anyhow::ensure!(
            path.is_file(),
            "the store {} does not exist: `fab tick` makes it",
            path.display()
        );
        let home = layout::default_home().context("set FAB_HOME or HOME")?;
        let ui = fab::ui::Ui {
            store: path,
            layout: Layout { home: home.clone() },
            token: token()?,
            secret: fab::ui::secret()?,
            // A read-only fab has no owner, so the UI refuses each post.
            key: if cli.read_only {
                String::new()
            } else {
                fab::ui::key(&home)?
            },
        };
        let mut binary = fab::ui::Binary::current()?;
        return fab::ui::serve(
            &ui,
            addr,
            |addr| print(&serde_json::json!({"url": format!("http://{addr}/")})),
            // A new file that does not run does not stop the UI: the old code serves on.
            || {
                if let Err(err) = binary.run_if_changed() {
                    eprintln!("fab: {err:#}");
                }
            },
        );
    }
    anyhow::ensure!(!(cli.read_only && cli.command.changes()), READ_ONLY);
    let mut store = if cli.read_only {
        Store::open_read_only(&path)?
    } else {
        Store::open(&path)?
    };
    let actor = || {
        cli.actor
            .as_deref()
            .context("a change needs an actor: set --actor or FAB_ACTOR, for example to owner")
    };
    match cli.command {
        Command::Ui { .. } => unreachable!("the UI returns before the store opens to write"),
        Command::Task(command) => match command {
            TaskCommand::Add {
                title,
                body,
                parent,
                project,
                after,
                priority,
            } => print(&task::add_to(
                &mut store,
                actor()?,
                project.as_deref(),
                &title,
                &body,
                parent,
                &after,
                priority,
            )?),
            TaskCommand::List { state } => print(&task::list(&store, state)?),
            TaskCommand::Show { id } => print(&task::show(&store, id)?),
            TaskCommand::Priority { id, priority } => {
                print(&task::prioritize(&mut store, actor()?, id, priority)?)
            }
            TaskCommand::Done { id } => print(&task::done(&mut store, actor()?, id)?),
            TaskCommand::Wait { id, after } => print(&wait::add(&mut store, actor()?, id, &after)?),
            TaskCommand::Unwait { id, after } => {
                print(&wait::remove(&mut store, actor()?, id, &after)?)
            }
            TaskCommand::Drop { id, reason } => {
                print(&task::drop(&mut store, actor()?, id, &reason)?)
            }
            TaskCommand::Edit { id, title, body } => print(&task::edit(
                &mut store,
                actor()?,
                id,
                title.as_deref(),
                body.as_deref(),
            )?),
        },
        Command::Project(command) => match command {
            ProjectCommand::Add { name, repository } => {
                print(&project::add(&mut store, actor()?, &name, &repository)?)
            }
            ProjectCommand::List => print(&project::list(&store)?),
            ProjectCommand::Show { name } => print(&project::show(&store, &name)?),
        },
        Command::Decision(command) => match command {
            DecisionCommand::Ask {
                task,
                question,
                options,
                recommendation,
            } => print(&decision::ask(
                &mut store,
                actor()?,
                task,
                &decision::Question {
                    question,
                    options,
                    recommendation,
                },
            )?),
            DecisionCommand::List { all } => print(&decision::list(&store, all)?),
            DecisionCommand::Show { id } => print(&decision::show(&store, id)?),
            DecisionCommand::Answer { id, answer } => {
                print(&decision::answer(&mut store, actor()?, id, &answer)?)
            }
        },
        Command::Run(command) => match command {
            RunCommand::List { task } => print(&session::list_runs(&store, task)?),
            RunCommand::Show {
                id,
                prompt,
                transcript,
            } => {
                let files = run::Files { prompt, transcript };
                // The view of a builder has no token, and the files of its runs have none.
                let token = match token() {
                    Ok(token) => token,
                    Err(_) if cli.read_only || !(prompt || transcript) => String::new(),
                    Err(err) => return Err(err),
                };
                let home = layout::default_home().context("set FAB_HOME or HOME")?;
                print(&run::show(&store, &Layout { home }, id, files, &token)?)
            }
        },
        Command::Routine(command) => match command {
            RoutineCommand::Add {
                title,
                body,
                every,
                event,
            } => {
                let trigger = match (every, event) {
                    (Some(seconds), _) => routine::Trigger::Every(seconds),
                    (None, Some(kind)) => routine::Trigger::Event(kind),
                    (None, None) => unreachable!("clap requires --every or --event"),
                };
                print(&routine::add(
                    &mut store,
                    actor()?,
                    &title,
                    &body,
                    &trigger,
                )?)
            }
            RoutineCommand::List => print(&routine::list(&store)?),
            RoutineCommand::Show { id } => print(&routine::show(&store, id)?),
            RoutineCommand::Stop { id } => print(&routine::stop(&mut store, actor()?, id)?),
            RoutineCommand::Start { id } => print(&routine::start(&mut store, actor()?, id)?),
        },
        Command::Objective(command) => match command {
            ObjectiveCommand::Add {
                title,
                statement,
                every,
            } => print(&objective::add(
                &mut store,
                actor()?,
                &title,
                &statement,
                every,
            )?),
            ObjectiveCommand::List => print(&objective::list(&store)?),
            ObjectiveCommand::Show { id } => print(&objective::show(&store, id)?),
            ObjectiveCommand::Retire { id } => print(&objective::retire(&mut store, actor()?, id)?),
        },
        Command::Events { subject, after } => print(&event::list(
            &store,
            &event::Filter {
                subject,
                after,
                ..Default::default()
            },
        )?),
        Command::Status => {
            let home = layout::default_home().context("set FAB_HOME or HOME")?;
            let status = status::get(&store, &Layout { home }, fab::now())?;
            let summary = summary::get(&store, Ok(&status))?;
            print(&StatusReport { status, summary })
        }
        Command::Resume => {
            tick::resume(&mut store, actor()?)?;
            print(&event::list(
                &store,
                &event::Filter {
                    limit: Some(1),
                    ..Default::default()
                },
            )?)
        }
        Command::Tick {
            repo,
            owner,
            slots,
            model,
            timeout,
        } => {
            let newest = event::Filter {
                limit: Some(1),
                ..Default::default()
            };
            let before = event::list(&store, &newest)?.last().map(|e| e.id);
            let settings = tick::Settings {
                slots,
                now: fab::now(),
            };
            let home = layout::default_home().context("set FAB_HOME or HOME")?;
            let layout = Layout { home };
            let result = run_tick(&mut store, &path, repo, owner, model, timeout, &settings);
            // The status shows that the loop runs, also when the tick fails. `fab status` prints
            // the error, so the file gets it without the token of the agent. With no token, the
            // error cannot have it.
            let error = result.as_ref().err().map(|err| {
                let error = format!("{err:#}");
                token().map_or_else(|_| error.clone(), |t| fab::sandbox::redact(&error, &t))
            });
            // The error of the tick comes first: it can be the cause of an error of the record.
            let recorded = status::ticked(&layout, fab::now(), error.as_deref());
            result?;
            recorded?;
            let after = event::Filter {
                after: before,
                ..Default::default()
            };
            print(&event::list(&store, &after)?)
        }
    }
}

/// Runs one tick on the repositories of the projects, with builders in sandboxes. `repo`, if
/// given, must be the repository of the project fab.
fn run_tick(
    store: &mut Store,
    path: &std::path::Path,
    repo: Option<String>,
    owner: Option<String>,
    model: String,
    timeout: String,
    settings: &tick::Settings,
) -> Result<()> {
    let home = layout::default_home().context("set FAB_HOME or HOME")?;
    let layout = Layout { home };
    let fab = project::show(store, project::FAB)?;
    if let Some(repo) = repo.filter(|r| !r.eq_ignore_ascii_case(&fab.repository)) {
        anyhow::bail!(
            "--repo is {repo}, but the repository of the project fab is {}",
            fab.repository
        );
    }
    let owner =
        owner.unwrap_or_else(|| fab.repository.split('/').next().unwrap_or_default().into());
    // The forge of the fab is always up to date: its mirror gives the charter of the fab to the
    // builders of the other projects.
    let forge = GitHub::new(&fab, &owner, &layout)?;
    let mut projects = Vec::new();
    for t in task::list(store, task::States::Open)? {
        if t.project != project::FAB
            && !projects
                .iter()
                .any(|p: &project::Project| p.name == t.project)
        {
            projects.push(project::show(store, &t.project)?);
        }
    }
    let author = forge.author()?;
    let forges = Repositories::new(forge, &projects, &owner, &layout);
    let runner = Sandbox {
        layout,
        agent: fab::sandbox::which("claude")?,
        fab: std::env::current_exe()
            .and_then(|exe| exe.canonicalize())
            .context("cannot find the real path of the command fab")?,
        store: path.to_path_buf(),
        token: token()?,
        model,
        timeout,
        author,
    };
    tick::tick(store, &forges, &runner, settings)
}

fn default_store() -> Result<PathBuf> {
    Ok(layout::default_home()
        .context("set FAB_HOME, FAB_STORE, or HOME")?
        .join("store.db"))
}

/// The subscription token of the builders: `$FAB_OAUTH_TOKEN`, or the line `FAB_OAUTH_TOKEN=` in
/// `~/.config/fab/env`. The file is read as data, not run.
fn token() -> Result<String> {
    if let Ok(token) = std::env::var("FAB_OAUTH_TOKEN") {
        return Ok(token);
    }
    let home = std::env::var_os("HOME").context("set HOME or FAB_OAUTH_TOKEN")?;
    let file = PathBuf::from(home).join(".config/fab/env");
    let text = std::fs::read_to_string(&file)
        .with_context(|| format!("set FAB_OAUTH_TOKEN, or put it in {}", file.display()))?;
    text.lines()
        .rev()
        .find_map(|line| line.strip_prefix("FAB_OAUTH_TOKEN="))
        .map(str::to_string)
        .with_context(|| format!("{} has no line FAB_OAUTH_TOKEN=", file.display()))
}

fn print(value: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// What `fab status` prints: the status of the fab, and the summary for the owner, in one object.
#[derive(Serialize)]
struct StatusReport {
    #[serde(flatten)]
    status: status::Status,
    #[serde(flatten)]
    summary: summary::Summary,
}
