//! Programs offered by the process rules window, independent of the UI.

use crate::model::same_executable_name;
use crate::search_fold;
use argus_core::ProcessRow;
use argus_core::rules::ProcessRule;

/// A program to make a rule for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// Its executable's name.
    pub name: String,
    /// How many processes it has now; none for one named by typing alone.
    pub running: usize,
    /// The process that stands for it, for its icon and description: one
    /// with a window of its own where there is one.
    pub process: Option<usize>,
    /// The rule it has already, by its id.
    pub rule: Option<String>,
}

/// The programs to choose from for the text `typed`: first the one it names,
/// running or not, then the others running now whose name or description
/// holds it, those with a window first, then by name.
pub fn programs(processes: &[ProcessRow], rules: &[ProcessRule], typed: &str) -> Vec<Program> {
    let query = search_fold::fold(typed.trim());
    let typed = program_name(typed);
    let is_named = |name: &str| {
        let typed = typed.as_deref();
        typed.is_some_and(|typed| same_executable_name(typed, name))
    };
    let mut found: std::collections::HashMap<String, (usize, Program)> = Default::default();
    for (index, process) in processes.iter().enumerate() {
        #[cfg(target_os = "macos")]
        let allowed = argus_core::actions::acts_on(process.pid);
        #[cfg(not(target_os = "macos"))]
        let allowed = process.pid > 4;
        if !allowed || process.name.is_empty() {
            continue;
        }
        match found.entry(process.name.to_lowercase()) {
            std::collections::hash_map::Entry::Occupied(mut known) => {
                let (shown, known) = known.get_mut();
                known.running += 1;
                if process.app_window && !processes[*shown].app_window {
                    *shown = index;
                }
            }
            std::collections::hash_map::Entry::Vacant(new) => {
                let program = Program {
                    name: process.name.to_string(),
                    running: 1,
                    process: None,
                    rule: None,
                };
                new.insert((index, program));
            }
        }
    }
    let mut listed: Vec<((bool, bool, String), Program)> = found
        .into_iter()
        .filter(|(name, (shown, _))| {
            let described = processes[*shown].description.as_deref();
            is_named(name)
                || search_fold::contains(name, &query)
                || described.is_some_and(|text| search_fold::contains(text, &query))
        })
        .map(|(name, (shown, mut program))| {
            program.process = Some(shown);
            let order = (!is_named(&name), !processes[shown].app_window, name);
            (order, program)
        })
        .collect();
    listed.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let named = listed.first().is_some_and(|(order, _)| !order.0);
    let typed = typed.filter(|_| !named).map(|name| Program {
        name,
        running: 0,
        process: None,
        rule: None,
    });
    typed
        .into_iter()
        .chain(listed.into_iter().map(|(_, program)| program))
        .map(|mut program| {
            program.rule = rules
                .iter()
                .find(|rule| same_executable_name(&rule.name, &program.name))
                .map(|rule| rule.id.clone());
            program
        })
        .collect()
}
/// Names are executable file names. Accept a pasted path, but do not
/// invent a file extension or treat backslashes in a Mac name as separators.
pub fn program_name(typed: &str) -> Option<String> {
    let typed = typed.trim().trim_matches('"');
    let name = typed.rsplit('/').next()?.trim();
    if matches!(name, "" | "." | "..")
        || name.chars().any(char::is_control)
        || ["launchd", "kernel_task"]
            .iter()
            .any(|n| same_executable_name(n, name))
    {
        return None;
    }
    Some(name.to_owned())
}

/// How many processes of the program `name` run now, and the one that stands
/// for them.
pub fn running<'a>(processes: &'a [ProcessRow], name: &str) -> (usize, Option<&'a ProcessRow>) {
    let mut count = 0;
    let mut shown: Option<&ProcessRow> = None;
    for process in processes
        .iter()
        .filter(|process| same_executable_name(&process.name, name))
    {
        count += 1;
        if shown.is_none_or(|shown| process.app_window && !shown.app_window) {
            shown = Some(process);
        }
    }
    (count, shown)
}

#[cfg(test)]
mod tests {
    use super::{program_name, programs, running};
    use argus_core::{ProcessRow, rules::ProcessRule};

    #[test]
    fn names_in_paths_match_the_name_of_the_executable() {
        assert_eq!(
            program_name("\"/Applications/Editor.app/Contents/MacOS/Editor\"").as_deref(),
            Some("Editor")
        );
        assert_eq!(
            program_name(r" Hello\World ").as_deref(),
            Some(r"Hello\World")
        );
        for name in ["", ".", "..", "/tmp/", "kernel_task", "launchd", "a\nb"] {
            assert_eq!(program_name(name), None);
        }
    }

    #[test]
    fn offers_running_programs_once_and_marks_existing_rules() {
        let row = |pid, name: &str, app_window| ProcessRow {
            pid,
            name: name.into(),
            app_window,
            ..Default::default()
        };
        let mut editor = row(31, "éditeur", true);
        editor.description = Some("Contoso".into());
        let items = [
            row(1, "launchd", false),
            row(20, "helper", false),
            row(30, "Éditeur", false),
            editor,
        ];
        let rules = [ProcessRule {
            id: "one".into(),
            name: "ÉDITEUR".into(),
            enabled: true,
            priority: None,
            efficiency: None,
        }];
        let offered = programs(&items, &rules, "");
        assert_eq!(offered.len(), 2);
        assert_eq!(offered[0].process, Some(3));
        assert_eq!(offered[0].running, 2);
        assert_eq!(offered[0].rule.as_deref(), Some("one"));
        assert_eq!(programs(&items, &rules, "Éditeur"), offered[..1]);
        assert_eq!(programs(&items, &rules, "/tmp/Éditeur"), offered[..1]);
        let search = programs(&items, &rules, "contoso");
        assert_eq!(search[0].running, 0);
        assert_eq!(search[1].running, 2);
        assert_eq!(running(&items, "ÉDITEUR").1.unwrap().pid, 31);
    }
}
