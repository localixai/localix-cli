//! A connection whose silence is waited out a moment at a time, for Windows: there a read that has
//! begun does not end as its socket is shut down, so a request nobody wants any more would go on
//! until its host spoke. Between two moments it is seen that the agent was shut down
//! (`Wait::watched`). The library's own connectors make the connection; this one stands between the
//! socket and its TLS.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use ureq::Error;
use ureq::unversioned::transport::{
    Buffers, ConnectProxyConnector, ConnectionDetails, Connector, NativeTlsConnector, NextTimeout,
    ShutdownHandle, TcpConnector, Transport,
};

use crate::waiting::LOOK;

/// The connections of an agent: through a proxy or straight, looked at, then over TLS.
pub(crate) fn connector() -> impl Connector {
    ().chain(ConnectProxyConnector::default())
        .chain(TcpConnector::default())
        .chain(Looking)
        .chain(NativeTlsConnector::default())
}

/// Makes each connection a [`Looked`].
#[derive(Debug)]
struct Looking;

impl<In: Transport> Connector<In> for Looking {
    type Out = Looked<In>;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        chained: Option<In>,
    ) -> Result<Option<Self::Out>, Error> {
        let Some(inner) = chained else {
            return Ok(None);
        };
        let shut = Arc::new(Shut::default());
        let handle: Arc<dyn ShutdownHandle> = Arc::<Shut>::clone(&shut);
        (details.register_shutdown)(Arc::downgrade(&handle))?;
        Ok(Some(Looked { inner, shut }))
    }
}

/// Whether the agent was shut down.
#[derive(Debug, Default)]
struct Shut(AtomicBool);

impl ShutdownHandle for Shut {
    fn shutdown(&self) {
        self.0.store(true, Ordering::Release);
    }
}

/// A connection that sees it was shut down within a moment, whatever its host does.
#[derive(Debug)]
struct Looked<T> {
    inner: T,
    shut: Arc<Shut>,
}

impl<T: Transport> Transport for Looked<T> {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let started = Instant::now();
        // The silence allowed is counted here, as no moment is as long as it.
        let limit = timeout.for_read();
        loop {
            if self.shut.0.load(Ordering::Acquire) {
                return Err(Error::Io(std::io::ErrorKind::ConnectionAborted.into()));
            }
            let left = limit.after.saturating_sub(started.elapsed());
            let moment = NextTimeout {
                after: left.min(LOOK).into(),
                reason: limit.reason,
                per_read: None,
                ..timeout
            };
            match self.inner.await_input(moment) {
                Err(Error::Timeout(_)) if left > LOOK => {}
                answered => return answered,
            }
        }
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}

#[cfg(test)]
#[path = "looking_tests.rs"]
mod tests;
