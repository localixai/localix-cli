use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::mcp::config::parse;
use crate::mcp::failure::Failure;
use crate::mcp::known::Known;
use crate::mcp::peer::Peer;
use crate::mcp::tests::{SERVER, server};
use crate::shell::Scope;
use crate::testing::Scratch;
use crate::workspace::Workspace;

const SOON: Duration = Duration::from_secs(10);

/// A pool of one server, and how often it was started.
struct Lab {
    dir: Scratch,
    pool: Pool,
    starts: AtomicUsize,
}

impl Lab {
    fn new() -> Self {
        let dir = Scratch::new();
        let script = dir.file("server.sh", SERVER);
        let pool = Pool::default();
        let config = vec![server(&script, "normal", &[])];
        pool.replace(parse(config, true).unwrap(), false).unwrap();
        Self {
            dir,
            pool,
            starts: AtomicUsize::new(0),
        }
    }

    fn lend<'e>(
        &self,
        entry: &'e Entry,
        scope: Scope,
        wait: Duration,
    ) -> Result<Lent<'e>, Failure> {
        let within = (Instant::now() + wait, &(|| false) as &dyn Fn() -> bool);
        entry.lend(scope, within, |server| {
            self.starts.fetch_add(1, Ordering::SeqCst);
            let workspace = Workspace::new(self.dir.path()).unwrap();
            // The scope is the pool's to keep apart; the process needs no sandbox here.
            let open = Scope::Open;
            Peer::stdio(
                server,
                &workspace,
                &[],
                open,
                Instant::now() + SOON,
                &|| false,
            )
        })
    }

    fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }
}

#[test]
fn uses_in_one_scope_share_a_connection_and_one_in_another_waits_for_them() {
    let lab = Lab::new();
    let entry = &lab.pool.entries()[0];
    let first = lab.lend(entry, Scope::Open, SOON).unwrap();
    let second = lab.lend(entry, Scope::Open, SOON).unwrap();
    assert_eq!(lab.starts(), 1);
    // The server is not ended under its uses: a use in another scope runs out of time instead.
    let late = lab.lend(entry, Scope::ReadOnly, Duration::from_millis(100));
    assert!(matches!(late, Err(Failure::Abandoned(_))));
    drop(first);
    std::thread::scope(|scope| {
        let waits = (std::thread::Builder::new().name("waits".into()))
            .spawn_scoped(scope, || lab.lend(entry, Scope::ReadOnly, SOON).is_ok())
            .unwrap();
        drop(second);
        assert!(waits.join().unwrap());
    });
    assert_eq!(lab.starts(), 2, "started anew in the other scope");
}

#[test]
fn a_broken_connection_is_left_to_its_uses_and_the_next_makes_another() {
    let lab = Lab::new();
    let entry = &lab.pool.entries()[0];
    let first = lab.lend(entry, Scope::Open, SOON).unwrap();
    let second = lab.lend(entry, Scope::Open, SOON).unwrap();
    first.broken();
    let third = lab.lend(entry, Scope::Open, SOON).unwrap();
    assert_eq!(lab.starts(), 2);
    // What the others do with the old one no longer reaches the new.
    second.broken();
    drop((first, second));
    let running = entry.running().unwrap();
    assert!(std::ptr::eq(Arc::as_ptr(&running), third.peer()));
}

#[test]
fn a_start_that_fails_or_panics_leaves_the_server_to_the_next_use() {
    let lab = Lab::new();
    let entry = &lab.pool.entries()[0];
    let within = || (Instant::now() + SOON, &(|| false) as &dyn Fn() -> bool);
    let failed = entry.lend(Scope::Open, within(), |_| Err(Failure::Broken("no")));
    assert!(matches!(failed, Err(Failure::Broken("no"))));
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        entry.lend(Scope::Open, within(), |_| panic!("a bug in the start"))
    }));
    assert!(panicked.is_err());
    assert!(lab.lend(entry, Scope::Open, SOON).is_ok());
}

/// A server over HTTP named `name`.
fn named(name: &str) -> Server {
    let config = json!({"type":"http","name":name,"url":"http://shop.test/mcp"});
    parse(vec![config], true).unwrap().remove(0)
}

#[test]
fn a_program_calls_each_server_by_a_name_of_its_own_that_the_language_has_no_use_for() {
    let names = ["web-shop", "web.shop", "print", "2nd", "Promise", "café"];
    let pool = Pool::new(names.map(named).into(), None);
    let called: Vec<String> = pool
        .entries()
        .iter()
        .map(|entry| entry.alias.clone())
        .collect();
    let expected = [
        "web_shop",
        "web_shop_",
        "print_",
        "_2nd",
        "Promise_",
        "caf_",
    ];
    assert_eq!(called, expected);
    assert_eq!(pool.called("web_shop_").unwrap().server.name, "web.shop");
}

#[test]
fn the_servers_share_the_room_there_is_and_one_that_cannot_be_used_says_why() {
    let pool = Pool::new(["shop", "bank"].map(named).into(), None);
    let [shop, bank] = &pool.entries()[..] else {
        panic!("two servers");
    };
    let tools =
        (0..400).map(|at| json!({"name": format!("tool_{at}"), "description": "x".repeat(90)}));
    shop.listed(&tools.collect());
    bank.fail("it would not start".into());
    let told = pool.told();
    assert!(told.len() < ROOM, "{}", told.len());
    assert!(told.contains("shop.tool_0(") && told.contains(" more: "));
    let refused = "bank: it cannot be used in this session: it would not start\n";
    assert!(told.ends_with(refused));
}

#[test]
fn what_is_known_of_a_server_is_that_servers_alone() {
    let kept = Scratch::new();
    let known = |server: Server| {
        let pool = Pool::new(vec![server], Some(kept.path().into()));
        let entry = pool.entries().remove(0);
        entry.known(Known::is_empty)
    };
    let plugin = |folder: &str| {
        let folder = Path::new(folder);
        let args = vec!["server.js".into()];
        Server::plugin("shop", Path::new("node"), args, vec![], [folder; 3])
    };
    let pool = Pool::new(vec![plugin("/a")], Some(kept.path().into()));
    pool.entries()[0].listed(&json!([{"name": "list"}]));
    pool.entries()[0].keep();
    assert!(!known(plugin("/a")), "kept for the next session");
    // The same words in another folder start another program.
    assert!(known(plugin("/b")));
    assert!(known(named("shop")));
}
