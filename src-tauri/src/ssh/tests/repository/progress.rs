use super::*;
use crate::remote::{deploy::Record, progress::Stream, transport};

#[test]
#[ignore = "requires disposable SSH lab"]
fn t13_bounded_output_and_unusual_input() {
    let (master, root) = fresh();
    let branch = "feature/A&B;v2<sale>'";
    fixture_step(&root,&format!("git(bare,'update-ref', 'refs/heads/'+{branch:?},'refs/heads/feature/cart')\nprint('true')"));
    for invalid in ["../Shop A", "/home/lab\ninvalid", "/home/lab\0bad"] {
        assert!(call::<Repository>(
            &master.socket(),
            Request::Resolve {
                path: invalid.into()
            }
        )
        .is_err());
    }
    let inputs = selection(&master, &root, "main", "release", &[branch], "loud");
    let mut invalid = inputs.clone();
    invalid.script.push_str(" --verbose");
    assert!(preview(&master, invalid).is_err());
    let review = preview(&master, inputs).unwrap();
    let mut stream = Stream::new(review.id, 1);
    let mut events = vec![];
    let record: Record = transport::execute(
        &master.socket(),
        &Request::Deploy {
            review: Box::new(review.clone()),
        },
        Duration::from_secs(35),
        |item| {
            events.push(stream.next(item)?);
            Ok(())
        },
    )
    .unwrap();
    record.validate(&review).unwrap();
    assert!(events.len() < 40);
    assert_eq!(events.first().unwrap().text, "preflight");
    assert_eq!(events.last().unwrap().text, "complete");
    assert!(events.iter().any(|event| event.text == "Update recorded."));
    assert!(events
        .iter()
        .any(|event| event.text.contains("hidden for privacy")));
    assert!(events
        .iter()
        .any(|event| event.text == "Output limit reached."));
    let saved = run_record(&root, &review);
    assert_eq!(saved["script"], "succeeded");
    assert_eq!(saved["merges"][0]["name"], branch);
    assert!(!saved.to_string().contains("Update recorded."));
    for content in [serde_json::to_string(&events).unwrap(), saved.to_string()] {
        for secret in [
            "TEST_SECRET",
            "password=",
            "PRIVATE KEY",
            "<script>",
            "\\u001b",
        ] {
            assert!(!content.contains(secret));
        }
        assert!(content.len() < 16 * 1024);
    }
    assert!(stream
        .next(serde_json::to_value(&events[0]).unwrap())
        .is_err());
    assert_eq!(
        fixture_step(&root, INSPECT)["calls"]
            .as_str()
            .unwrap()
            .lines()
            .count(),
        1
    );
}
