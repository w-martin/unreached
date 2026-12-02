use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;

/// Where the command line writes: the process's standard streams, or buffers for the in-process mode.
pub struct Context {
    pub out: Box<dyn Write>,
    pub err: Box<dyn Write>,
}

impl Context {
    #[must_use]
    pub fn from_process() -> Self {
        Self {
            out: Box::new(io::stdout()),
            err: Box::new(io::stderr()),
        }
    }

    /// A context whose output is kept, returned with the two buffers holding standard output and error.
    #[must_use]
    pub fn captured() -> (Self, Capture, Capture) {
        let out = Capture::default();
        let err = Capture::default();
        let context = Self {
            out: Box::new(out.clone()),
            err: Box::new(err.clone()),
        };
        (context, out, err)
    }
}

/// A buffer the command line writes into, shared with whoever reads it afterwards.
#[derive(Clone, Default)]
pub struct Capture(Rc<RefCell<Vec<u8>>>);

impl Capture {
    /// Everything written so far, as text (invalid UTF-8 replaced).
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.borrow()).into_owned()
    }
}

impl Write for Capture {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
