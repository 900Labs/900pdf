use std::collections::HashMap;
use std::fs::File;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::thread::{self, JoinHandle};

use pdfium_render::prelude::{PdfDocument, Pdfium};
use uuid::Uuid;

use crate::pdf_engine::bindings::new_pdfium;
use crate::utils::error::{AppError, AppResult};

type Documents<'a> = HashMap<Uuid, PdfDocument<'a>>;
type Job = Box<dyn for<'a> FnOnce(&'a Pdfium, &mut Documents<'a>) + Send>;

// Reuse the active worker, but let its last owner shut down the native binding.
static WORKER: Mutex<Weak<PdfiumWorker>> = Mutex::new(Weak::new());

pub(super) enum PdfiumSource {
    File(File),
    PasswordProtected(Vec<u8>, String),
}

pub(super) struct PdfiumWorker {
    sender: Option<mpsc::Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl PdfiumWorker {
    pub(super) fn shared() -> AppResult<Arc<Self>> {
        let mut current = WORKER
            .lock()
            .map_err(|_| AppError::PdfEngine("PDF worker registry is unavailable".into()))?;
        if let Some(worker) = current.upgrade() {
            return Ok(worker);
        }

        let (sender, jobs) = mpsc::channel::<Job>();
        let (started, ready) = mpsc::sync_channel(0);
        let thread = thread::Builder::new()
            .name("900pdf-pdfium".into())
            .spawn(move || {
                let pdfium = match new_pdfium() {
                    Ok(pdfium) => pdfium,
                    Err(error) => {
                        let _ = started.send(Err(error));
                        return;
                    }
                };
                if started.send(Ok(())).is_err() {
                    return;
                }

                // Documents borrow this binding and drop before it, on this thread.
                let mut documents = HashMap::new();
                // Tear down the worker after a Rust panic without unwinding
                // over the binding's process-wide PDFium mutex guard.
                let result = catch_unwind(AssertUnwindSafe(|| {
                    for job in jobs {
                        job(&pdfium, &mut documents);
                    }
                }));
                if result.is_err() {
                    log::error!("PDF worker stopped after an operation panicked");
                }
            })
            .map_err(|error| AppError::PdfEngine(format!("Could not start PDF worker: {error}")))?;

        let worker = Arc::new(Self {
            sender: Some(sender),
            thread: Some(thread),
        });
        ready.recv().map_err(|_| stopped())??;
        *current = Arc::downgrade(&worker);
        Ok(worker)
    }

    pub(super) fn open(&self, source: PdfiumSource) -> AppResult<Uuid> {
        self.call(move |pdfium, documents| {
            let id = Uuid::new_v4();
            let document = match source {
                PdfiumSource::File(file) => pdfium.load_pdf_from_reader(file, None)?,
                PdfiumSource::PasswordProtected(bytes, password) => {
                    pdfium.load_pdf_from_byte_vec(bytes, Some(&password))?
                }
            };
            documents.insert(id, document);
            Ok(id)
        })
    }

    pub(super) fn with_document<R: Send + 'static>(
        &self,
        id: Uuid,
        operation: impl FnOnce(&mut PdfDocument<'_>) -> AppResult<R> + Send + 'static,
    ) -> AppResult<R> {
        self.call(move |_, documents| {
            let document = documents
                .get_mut(&id)
                .ok_or_else(|| AppError::NotFound("PDF document has closed".into()))?;
            operation(document)
        })
    }

    pub(super) fn close(&self, id: Uuid) {
        if self.is_worker_thread() {
            // A job may drop a captured handle. Let that job finish first.
            let _ = self.send(Box::new(move |_, documents| {
                documents.remove(&id);
            }));
        } else {
            let _ = self.call(move |_, documents| {
                documents.remove(&id);
                Ok(())
            });
        }
    }

    fn call<R: Send + 'static>(
        &self,
        operation: impl for<'a> FnOnce(&'a Pdfium, &mut Documents<'a>) -> AppResult<R> + Send + 'static,
    ) -> AppResult<R> {
        if self.is_worker_thread() {
            return Err(AppError::PdfEngine("Nested PDF worker operation".into()));
        }
        let (result, receive) = mpsc::sync_channel(1);
        self.send(Box::new(move |pdfium, documents| {
            let _ = result.send(operation(pdfium, documents));
        }))?;
        receive.recv().map_err(|_| stopped())?
    }

    fn send(&self, job: Job) -> AppResult<()> {
        self.sender
            .as_ref()
            .ok_or_else(stopped)?
            .send(job)
            .map_err(|_| stopped())
    }

    fn is_worker_thread(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|worker| worker.thread().id() == thread::current().id())
    }
}

impl Drop for PdfiumWorker {
    fn drop(&mut self) {
        drop(self.sender.take());
        if !self.is_worker_thread() {
            if let Some(thread) = self.thread.take() {
                if thread.join().is_err() {
                    log::error!("PDF worker stopped unexpectedly");
                }
            }
        }
    }
}

fn stopped() -> AppError {
    AppError::PdfEngine("PDF worker stopped unexpectedly".into())
}
