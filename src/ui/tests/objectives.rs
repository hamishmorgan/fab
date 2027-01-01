//! Tests of the objectives on the overview, and of the page of each objective.

use super::*;
use crate::objective::{self, Assessment};
use crate::tick::NewTask;

impl Fixture {
    /// Adds an objective that a daily routine assesses.
    pub(super) fn objective(&mut self, title: &str, statement: &str) -> i64 {
        let every = routine::Trigger::Every(86400);
        objective::add(&mut self.store, "tester", title, statement, &[every])
            .unwrap()
            .id
    }

    /// Assesses objective `id` from the task of its routine, and gives that task and the tasks
    /// that the assessment added.
    pub(super) fn assess(
        &mut self,
        id: i64,
        met: bool,
        reasons: &str,
        tasks: &[&str],
    ) -> (i64, Vec<i64>) {
        let routine = objective::show(&self.store, id).unwrap().routines[0].id;
        let task = self.fire_routine(routine);
        let assessment = Assessment {
            met,
            reasons: reasons.into(),
            tasks: tasks
                .iter()
                .map(|t| NewTask {
                    title: (*t).into(),
                    body: String::new(),
                    after: vec![],
                    after_entries: vec![],
                })
                .collect(),
        };
        let added = objective::assess(&mut self.store, "builder", id, task, &assessment).unwrap();
        // The tick marks the task of an assessment as done.
        task::done(&mut self.store, "fab", task).unwrap();
        (task, added)
    }

    /// The open task of routine `routine`. If it has none, the routines fire a day after each
    /// earlier firing, and this gives the task that `routine` adds.
    fn fire_routine(&mut self, routine: i64) -> i64 {
        let open = |f: &Self| {
            task::list(&f.store, task::States::Open)
                .unwrap()
                .into_iter()
                .find(|t| t.routine == Some(routine))
                .map(|t| t.id)
        };
        if let Some(task) = open(self) {
            return task;
        }
        let fired = task::list(&self.store, task::States::All).unwrap().len();
        let now = 1_000_000 + 86400 * u64::try_from(fired).unwrap();
        routine::fire(&mut self.store, now).unwrap();
        open(self).unwrap_or_else(|| panic!("routine {routine} added no task"))
    }
}

#[test]
fn the_overview_lists_the_objectives_unmet_then_unknown_then_met() {
    let mut f = fixture();
    let met = f.objective("Met objective", "");
    let unknown = f.objective("Unknown objective", "");
    let unmet = f.objective("Unmet objective", "");
    let retired = f.objective("Retired objective", "");
    f.assess(met, true, "", &[]);
    f.assess(unmet, false, "", &["Work"]);
    objective::retire(&mut f.store, "tester", retired).unwrap();
    let page = f.page("/");
    let section = &page[at(&page, "<h2>Objectives</h2>")..];
    let section = &section[..at(section, "<h2>Done tasks</h2>")];
    let first = at(section, &format!("href=\"/objectives/{unmet}\""));
    let second = at(section, &format!("href=\"/objectives/{unknown}\""));
    let third = at(section, &format!("href=\"/objectives/{met}\""));
    assert!(first < second && second < third, "{section}");
    at(section, "Unmet objective");
    at(section, "unmet");
    at(section, "unknown");
    let assessed_at = objective::show(&f.store, met)
        .unwrap()
        .objective
        .assessed_at
        .unwrap();
    at(section, &assessed_at);
    assert!(!section.contains("Retired objective"), "{section}");
}

#[test]
fn the_page_of_an_objective_has_its_statement_state_routines_assessments_and_tasks() {
    let mut f = fixture();
    let id = f.objective("The objective", "Each command\nhas a test.");
    let (first, added) = f.assess(id, false, "The tick has no test.", &["Test the tick"]);
    task::done(&mut f.store, "tester", added[0]).unwrap();
    let (second, _) = f.assess(id, true, "Each command has a test.", &[]);
    objective::retire(&mut f.store, "tester", id).unwrap();
    let details = objective::show(&f.store, id).unwrap();

    let page = f.page(&format!("/objectives/{id}"));
    at(&page, "The objective");
    at(&page, "Each command\nhas a test.");
    at(&page, "State: met");
    at(&page, "Retired at");
    at(
        &page,
        &format!("href=\"/routines/{}\"", details.routines[0].id),
    );

    let assessments = &page[at(&page, "<h2>Assessments</h2>")..];
    let assessments = &assessments[..at(assessments, "<h2>Tasks</h2>")];
    let newer = at(assessments, &format!("href=\"/tasks/{second}\""));
    let older = at(assessments, &format!("href=\"/tasks/{first}\""));
    assert!(newer < older, "{assessments}");
    at(assessments, "The tick has no test.");
    at(assessments, "unmet");
    at(assessments, &details.assessments[0].at);

    let tasks = &page[at(&page, "<h2>Tasks</h2>")..];
    at(tasks, &format!("href=\"/tasks/{}\"", added[0]));
    at(tasks, "Test the tick");
    at(tasks, "(done)");
}

#[test]
fn an_objective_that_does_not_exist_is_not_found() {
    let f = fixture();
    assert_eq!(f.ui.get("/objectives/9").status, 404);
    assert_eq!(f.ui.get("/objectives/x").status, 404);
}

#[test]
fn an_event_about_an_objective_links_to_the_objective() {
    let mut f = fixture();
    let id = f.objective("The objective", "");
    at(
        &f.page("/events"),
        &format!("href=\"/objectives/{id}\">objective/{id}<"),
    );
}
