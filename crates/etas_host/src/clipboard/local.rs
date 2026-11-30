use super::*;
use crate::ActionInstance;
use std::sync::{Arc, Mutex};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod platform {
    #[derive(Default)]
    pub(super) struct Clipboard;
    impl Clipboard {
        pub(super) fn write_text(&mut self, _: String) -> Result<(), super::ClipboardError> {
            Err(super::ClipboardError::Unavailable)
        }
    }
}

#[derive(Clone, Default)]
pub struct LocalClipboardClient {
    clipboard: Arc<Mutex<platform::Clipboard>>,
}

impl std::fmt::Debug for LocalClipboardClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalClipboardClient")
    }
}

impl ClipboardClient for LocalClipboardClient {
    fn write_text<'a>(
        &'a self,
        request: ClipboardRequest,
        operation: &'a OperationContext,
    ) -> Pin<Box<dyn Future<Output = Result<ClipboardResponse, HostError>> + Send + 'a>> {
        let clipboard = self.clipboard.clone();
        Box::pin(async move {
            request.budget.check_time()?;
            operation.signal().check()?;
            if !request
                .authority
                .allows(&ActionInstance::new("Clipboard", "write_text", vec![]))
            {
                return Ok(ClipboardResponse {
                    id: request.id,
                    result: Err(ClipboardError::Denied),
                });
            }
            operation
                .run_blocking(request.budget.clone(), move |operation| {
                    operation.signal().check()?;
                    let result = match clipboard.lock() {
                        Ok(mut clipboard) => {
                            operation.signal().check()?;
                            request.budget.check_time()?;
                            clipboard.write_text(request.text)
                        }
                        Err(_) => Err(ClipboardError::Unavailable),
                    };
                    Ok(ClipboardResponse {
                        id: request.id,
                        result,
                    })
                })
                .await
        })
    }
}
