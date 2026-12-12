//! A class's worth of students, small and short enough for CI: everyone
//! joins, saves, survives a reconnect storm and submits, and the host's
//! records match what they sent.

use std::time::Duration;

use deskcheck_loadtest::{Options, run};

#[tokio::test(flavor = "multi_thread")]
async fn a_class_takes_an_exam_through_a_reconnect_storm() {
    let report = run(Options {
        students: 40,
        duration: Duration::from_secs(4),
        save_every: Duration::from_millis(250),
        storm: true,
        remote: None,
    })
    .await;
    println!("{report}");
    assert!(report.passed(), "{report}");
    assert_eq!(report.reconnect.count(), 40);
    assert_eq!(report.submit.count(), 40);
    assert!(report.saves >= 40 * 10);
}
