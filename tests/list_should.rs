//! Proof tier: `tt list` against a real jj repo.

mod common;

use common::TempRepo;
use tatami::cmd::list::{self, Format};
use tatami::jj::CliJj;

#[test]
fn shows_and_serializes_the_colocation_of_each_workspace() {
    // Issue #7: a workspace jj does not colocate by default can be bridged
    // or not at creation; `tt list` tells which is which, in both formats.
    let repo = TempRepo::init_non_colocated();
    repo.add_workspace_with("bridged", &["--colocate"]);
    repo.add_workspace_with("plain", &["--no-colocate"]);
    let jj = CliJj::at(repo.path().clone());

    let mut text = Vec::new();
    let mut json = Vec::new();
    list::run(&jj, Format::Text, &mut text).unwrap();
    list::run(&jj, Format::Json, &mut json).unwrap();

    let text = String::from_utf8(text).unwrap();
    // Rows read `{*| } {name}  …`: the current one carries a `*` marker.
    let line_of = |name: &str| {
        text.lines()
            .find(|line| {
                let mut tokens = line.split_whitespace();
                match tokens.next() {
                    Some("*") => tokens.next() == Some(name),
                    Some(first) => first == name,
                    None => false,
                }
            })
            .unwrap_or_else(|| panic!("no `{name}` line in:\n{text}"))
    };
    assert!(
        line_of("bridged").contains("colocated"),
        "a bridged workspace must be flagged: {}",
        line_of("bridged")
    );
    for name in ["default", "plain"] {
        assert!(
            !line_of(name).contains("colocated"),
            "`{name}` must carry no colocation flag: {}",
            line_of(name)
        );
    }

    let json: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let colocation: Vec<(String, bool)> = json
        .as_array()
        .unwrap()
        .iter()
        .map(|w| {
            (
                w["name"].as_str().unwrap().to_string(),
                w["colocated"].as_bool().unwrap(),
            )
        })
        .collect();
    let mut colocation = colocation;
    colocation.sort();
    assert_eq!(
        colocation,
        vec![
            ("bridged".to_string(), true),
            ("default".to_string(), false),
            ("plain".to_string(), false),
        ]
    );
}
