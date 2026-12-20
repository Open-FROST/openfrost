use super::*;
use std::sync::{mpsc, OnceLock};

const BURST: usize = ofw_nostr_net::QUEUE_SIZE;
const BUDGET: Duration = Duration::from_millis(250);

#[test]
fn quiet_relay_does_not_cost_one_idle_wait_per_command() {
    let (ep, task) = serve(|tls| {
        upgrade(tls);
        for i in 0..BURST {
            let prefix = format!(r#"["COUNT","{i}","#);
            assert!(request(tls, 1).starts_with(prefix.as_bytes()));
        }
        text(tls, r#"["NOTICE","received"]"#);
        assert_eq!(request(tls, 8), 1000u16.to_be_bytes());
    });
    run_burst(ep);
    task.join().unwrap();
}

fn run_burst(ep: ofw_nostr_net::Endpoint) {
    let (release, ready) = mpsc::sync_channel(1);
    let start = OnceLock::new();
    let mut worker = Worker::start(ep, move || {
        start
            .get_or_init(|| {
                ready.recv_timeout(WAIT).unwrap();
                Instant::now()
            })
            .elapsed()
    })
    .unwrap();
    let tx = link(&mut worker);
    let c = ChannelSecret::from_bytes(&[1; 16]).channel(Scope::Protocol);
    for i in 0..BURST {
        tx.send(Client::Count(&i.to_string(), Filter::new(&c)), BUDGET)
            .unwrap();
    }
    release.send(()).unwrap();
    assert!(matches!(next(&mut worker), Update::Reply(Relay::Notice(_))));
    worker.stop().unwrap();
}
