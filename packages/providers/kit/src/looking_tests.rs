use super::*;

use std::io::{Read, Write};
use std::time::Duration;

use ureq::Timeout;
use ureq::unversioned::transport::LazyBuffers;

/// A socket as Windows has it: a read that has begun ends at its timeout alone. Its host says
/// something at the read `speaks`.
#[derive(Debug)]
struct Socket {
    buffers: LazyBuffers,
    reads: usize,
    speaks: usize,
}

impl Transport for Socket {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }

    fn transmit_output(&mut self, _: usize, _: NextTimeout) -> Result<(), Error> {
        Ok(())
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "a read that lasts as long as it is given"
    )]
    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        self.reads += 1;
        if self.reads == self.speaks {
            return Ok(true);
        }
        std::thread::sleep(*timeout.after);
        Err(Error::Timeout(timeout.reason))
    }

    fn is_open(&mut self) -> bool {
        true
    }
}

fn looked(speaks: usize) -> Looked<Socket> {
    let inner = Socket {
        buffers: LazyBuffers::new(16, 16),
        reads: 0,
        speaks,
    };
    Looked {
        inner,
        shut: Arc::default(),
    }
}

fn given(whole: Duration, silence: Option<Duration>) -> NextTimeout {
    NextTimeout {
        after: whole.into(),
        reason: Timeout::Global,
        per_read: silence.map(Into::into),
        per_write: None,
    }
}

#[test]
fn a_silent_read_ends_within_a_moment_of_the_shutdown() {
    let mut connection = looked(0);
    let shut = Arc::clone(&connection.shut);
    let started = Instant::now();
    let answer = std::thread::scope(|scope| {
        let named = std::thread::Builder::new().name("silent".into());
        let read = named
            .spawn_scoped(scope, || {
                connection.await_input(given(Duration::from_secs(60), None))
            })
            .unwrap();
        shut.shutdown();
        read.join().unwrap()
    });
    assert!(matches!(answer, Err(Error::Io(_))), "{answer:?}");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_host_that_speaks_after_some_moments_is_heard() {
    let answer = looked(3).await_input(given(Duration::from_secs(60), None));
    assert!(matches!(answer, Ok(true)), "{answer:?}");
}

#[test]
fn a_silence_as_long_as_is_allowed_is_told_as_such() {
    let allowed = LOOK * 3;
    let started = Instant::now();
    let answer = looked(0).await_input(given(Duration::from_secs(60), Some(allowed)));
    assert!(
        matches!(answer, Err(Error::Timeout(Timeout::PerRead))),
        "{answer:?}"
    );
    assert!(started.elapsed() >= allowed);
    let answer = looked(0).await_input(given(LOOK, Some(allowed)));
    assert!(
        matches!(answer, Err(Error::Timeout(Timeout::Global))),
        "{answer:?}"
    );
}

#[test]
fn an_agent_of_such_connections_is_answered_as_any() {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap();
    let host = std::thread::Builder::new().name("host".into());
    let host = host
        .spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let _ = socket.read(&mut [0; 1024]).unwrap();
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .unwrap();
        })
        .unwrap();
    let agent = ureq::Agent::with_parts(
        ureq::config::Config::default(),
        connector(),
        ureq::unversioned::resolver::DefaultResolver::default(),
    );
    let mut answer = agent.get(format!("http://{address}/x")).call().unwrap();
    assert_eq!(answer.body_mut().read_to_string().unwrap(), "ok");
    host.join().unwrap();
}
