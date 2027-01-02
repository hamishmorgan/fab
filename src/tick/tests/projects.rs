//! Tests of the tick with a second project: each task works on the repository of its project.

use super::*;

impl Fab {
    /// Adds the project `site`, with the repository [`SITE`], and a task in it.
    fn add_site_task(&mut self, title: &str) -> i64 {
        if crate::project::show(&self.store, "site").is_err() {
            crate::project::add(&mut self.store, "owner", "site", SITE).unwrap();
        }
        task::add_to(
            &mut self.store,
            "owner",
            Some("site"),
            title,
            "The body.",
            None,
            &[],
            None,
        )
        .unwrap()
        .id
    }
}

#[test]
fn a_run_clones_the_repository_of_the_project_of_its_task() {
    let mut fab = Fab::new();
    fab.add("Fab work");
    fab.add_site_task("Site work");
    fab.tick();
    let started = fab.runner.started.borrow();
    let projects: Vec<&str> = started.iter().map(|s| s.project.as_str()).collect();
    assert_eq!(projects, ["fab", "site"]);
}

#[test]
fn the_commits_of_a_task_go_to_the_repository_of_its_project() {
    let mut fab = Fab::new();
    let task = fab.add_site_task("Site work");
    fab.tick();
    fab.end(task, Some("s1"), Fab::report("Done."));
    fab.tick();
    assert_eq!(*fab.site.pushed.borrow(), [task]);
    assert!(
        fab.forge.pushed.borrow().is_empty(),
        "nothing goes to the fab"
    );
    assert_eq!(fab.site.opened.borrow().len(), 1);
    assert!(fab.forge.opened.borrow().is_empty());
    let session = session::get(&fab.store, task).unwrap().unwrap();
    assert_eq!(session.pr, Some(101));
}

#[test]
fn the_gate_of_a_task_reads_the_pull_request_in_the_repository_of_its_project() {
    let mut fab = Fab::new();
    let task = fab.add_site_task("Site work");
    fab.tick();
    fab.end(task, Some("s1"), Fab::report("Done."));
    fab.tick();
    fab.site.prs.borrow_mut().insert(101, clean("s1"));
    // The fab has a pull request 101 too, which must not merge.
    let mut blocked = clean("f1");
    blocked.checks = Outcome::Failure;
    fab.forge.prs.borrow_mut().insert(101, blocked);
    fab.tick();
    assert_eq!(*fab.site.merged.borrow(), [(101, "s1".to_string())]);
    assert!(fab.forge.merged.borrow().is_empty());
    fab.site.prs.borrow_mut().get_mut(&101).unwrap().merged = true;
    fab.tick();
    assert_eq!(task::show(&fab.store, task).unwrap().task.state, "done");
}

#[test]
fn the_trust_record_of_the_repository_of_a_project_sends_its_protected_change_to_the_owner() {
    let mut fab = Fab::new();
    let task = fab.add_site_task("Site work");
    fab.tick();
    fab.end(task, Some("s1"), Fab::report("Done."));
    fab.tick();
    let mut pr = clean("s1");
    pr.level = Level::Protected;
    fab.site.prs.borrow_mut().insert(101, pr);
    fab.tick();
    assert!(fab.site.merged.borrow().is_empty());
    assert_eq!(*fab.site.review_requests.borrow(), [101]);
    assert!(fab.forge.review_requests.borrow().is_empty());
}

#[test]
fn the_first_prompt_of_another_project_puts_the_charter_of_the_fab_first() {
    let mut fab = Fab::new();
    fab.add_site_task("Site work");
    fab.tick();
    let prompt = fab.last_prompt();
    assert!(
        prompt.contains("This checkout is the repository owner/site of the project site"),
        "{prompt}"
    );
    assert!(prompt.contains("$FAB_CHARTER"), "{prompt}");
    assert!(
        prompt.contains("do not override the charter of the fab"),
        "{prompt}"
    );
    assert!(!prompt.contains("This checkout is the repository of the fab"));
}

#[test]
fn a_project_whose_forge_fails_stops_only_its_own_tasks() {
    let mut fab = Fab::new();
    crate::project::add(&mut fab.store, "owner", "lost", "owner/lost").unwrap();
    task::add_to(
        &mut fab.store,
        "owner",
        Some("lost"),
        "Lost work",
        "",
        None,
        &[],
        None,
    )
    .unwrap();
    let lost = 1;
    let mine = fab.add("Fab work");
    fab.tick();
    fab.end(mine, Some("f1"), Fab::report("Done."));
    // The task of the lost project starts, because the runner needs no forge to start.
    assert_eq!(fab.starts(), 2);
    fab.end(lost, Some("l1"), Fab::report("Done."));
    fab.tick();
    assert_eq!(fab.forge.opened.borrow().len(), 1, "the fab goes on");
    assert_eq!(fab.failures(), 1, "the lost project has no forge");
}
