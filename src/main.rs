//! `fab`: the command-line interface that controls the fab. Each command prints JSON.

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use fab::{Store, decision, event, task};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Controls the fab. Each command prints JSON.")]
struct Cli {
    /// The store. The default is store.db in $FAB_HOME, or in ~/.local/share/fab.
    #[arg(long, env = "FAB_STORE", global = true)]
    store: Option<PathBuf>,
    /// Who runs the command. Each change records it.
    #[arg(long, env = "FAB_ACTOR", default_value = "owner", global = true)]
    actor: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Add, list, show, and finish tasks.
    #[command(subcommand)]
    Task(TaskCommand),
    /// Ask, list, and answer decisions.
    #[command(subcommand)]
    Decision(DecisionCommand),
    /// List events, oldest first.
    Events {
        /// Only events about this record, for example task/1.
        #[arg(long)]
        subject: Option<String>,
        /// Only events with a larger id.
        #[arg(long)]
        after: Option<i64>,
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
    },
    /// List tasks, oldest first.
    List {
        #[arg(long, value_enum, default_value = "open")]
        state: State,
    },
    /// Show a task and its decisions.
    Show { id: i64 },
    /// Mark an open task as done.
    Done { id: i64 },
}

#[derive(Clone, Copy, ValueEnum)]
enum State {
    Open,
    Done,
    All,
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
    /// Answer an open decision.
    Answer { id: i64, answer: String },
}

fn main() {
    if let Err(err) = run(Cli::parse()) {
        eprintln!("fab: {err:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let mut store = Store::open(&cli.store.map_or_else(default_store, Ok)?)?;
    let actor = cli.actor.as_str();
    match cli.command {
        Command::Task(command) => match command {
            TaskCommand::Add {
                title,
                body,
                parent,
            } => print(&task::add(&mut store, actor, &title, &body, parent)?),
            TaskCommand::List { state } => {
                let states = match state {
                    State::Open => task::States::Open,
                    State::Done => task::States::Done,
                    State::All => task::States::All,
                };
                print(&task::list(&store, states)?)
            }
            TaskCommand::Show { id } => print(&task::show(&store, id)?),
            TaskCommand::Done { id } => print(&task::done(&mut store, actor, id)?),
        },
        Command::Decision(command) => match command {
            DecisionCommand::Ask {
                task,
                question,
                options,
                recommendation,
            } => print(&decision::ask(
                &mut store,
                actor,
                task,
                &question,
                &options,
                recommendation.as_deref(),
            )?),
            DecisionCommand::List { all } => print(&decision::list(&store, all)?),
            DecisionCommand::Answer { id, answer } => {
                print(&decision::answer(&mut store, actor, id, &answer)?)
            }
        },
        Command::Events { subject, after } => {
            print(&event::list(&store, &event::Filter { subject, after })?)
        }
    }
}

fn default_store() -> Result<PathBuf> {
    let home = match std::env::var_os("FAB_HOME") {
        Some(home) => PathBuf::from(home),
        None => {
            let Some(user_home) = std::env::var_os("HOME") else {
                anyhow::bail!("set FAB_HOME, FAB_STORE, or HOME");
            };
            PathBuf::from(user_home).join(".local/share/fab")
        }
    };
    Ok(home.join("store.db"))
}

fn print(value: &impl Serialize) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
