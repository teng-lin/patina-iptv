//! An import's progress is repainted at most once a frame, but its result
//! never waits for that frame: a throttle may delay intermediate updates,
//! never the last one. Here the host's clock never moves after the first
//! progress report, as an app clock that nobody advances, and the result
//! still arrives.
#![cfg(feature = "test-support")]

use iptv_providers::{
    SecretUrl,
    model::{M3uSourceConfig, Source, SourceConfig},
};
use iptv_runtime::{Ports, Runtime, data};
use iptv_store_sqlite::DatabaseKey;
use std::{cell::RefCell, rc::Rc, time::Duration};

/// A playlist long enough that its import reports progress before its result.
fn m3u(n: usize) -> String {
    let mut text = String::from("#EXTM3U\n");
    for i in 0..n {
        text.push_str(&format!(
            "#EXTINF:-1 tvg-id=\"syn.{i}\" group-title=\"Synthetic {}\",Synthetic Channel {i}\n\
             http://stream.example.test/live/{i}.ts\n",
            i % 40
        ));
    }
    text
}

#[derive(Debug, PartialEq)]
enum Seen {
    Progress,
    Done(Result<usize, String>),
}

#[test]
fn the_result_arrives_while_the_progress_frame_never_ends() {
    let directory = tempfile::tempdir().unwrap();
    let playlist = directory.path().join("synthetic.m3u");
    std::fs::write(&playlist, m3u(20_000)).unwrap();
    let ports = Ports::new(directory.path().join("data"), |_| {
        Ok(DatabaseKey::from_bytes([0x46; 32]))
    });
    let owner = Rc::new(Runtime::new(ports));
    // Every delay is a frame that never ends: nothing moves this clock.
    let frames = Rc::new(RefCell::new(0_usize));
    let started = frames.clone();
    owner.bind_tasks(
        |task| drop(tokio::task::spawn_local(task)),
        move |_| {
            *started.borrow_mut() += 1;
            Box::pin(std::future::pending())
        },
    );
    owner.start_services();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let executor = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    tokio::task::LocalSet::new().block_on(&executor, async {
        let (send, receive) = futures_channel::oneshot::channel();
        let send = RefCell::new(Some(send));
        let record = seen.clone();
        data::start_import(
            &owner,
            data::Job {
                source: Source {
                    name: "Synthetic frame".into(),
                    config: SourceConfig::M3u(M3uSourceConfig {
                        location: SecretUrl::new(playlist.to_str().unwrap()),
                        user_agent: None,
                        referrer: None,
                        origin: None,
                    }),
                },
                epg_url: None,
                stored: None,
                purpose: data::Purpose::Add,
                edit: false,
            },
            move |update| match update {
                data::Update::Progress(_) => record.borrow_mut().push(Seen::Progress),
                data::Update::Done(result) => {
                    record.borrow_mut().push(Seen::Done(
                        result
                            .map(|counts| counts.channels as usize)
                            .map_err(|failure| format!("{:?}", failure.kind)),
                    ));
                    if let Some(send) = send.borrow_mut().take() {
                        let _ = send.send(());
                    }
                }
            },
        );
        tokio::time::timeout(
            iptv_net::testing::scaled_duration(Duration::from_secs(20)),
            receive,
        )
        .await
        .unwrap_or_else(|_| {
            panic!(
                "the result waited for a progress frame that never ends \
                 ({} frame(s) started; updates: {:?})",
                frames.borrow(),
                seen.borrow()
            )
        })
        .unwrap();
    });
    let seen = seen.borrow();
    assert!(
        *frames.borrow() >= 1 && seen.first() == Some(&Seen::Progress),
        "the import reported progress and started a frame first: {seen:?}"
    );
    assert_eq!(
        seen.last(),
        Some(&Seen::Done(Ok(20_000))),
        "the result is the last update; no progress after it"
    );
    assert_eq!(
        seen.iter().filter(|s| matches!(s, Seen::Done(_))).count(),
        1,
        "{seen:?}"
    );
    assert!(owner.drain_services());
}
