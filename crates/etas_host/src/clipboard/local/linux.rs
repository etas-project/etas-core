use super::ClipboardError;

#[derive(Default)]
pub(super) struct Clipboard(Option<arboard::Clipboard>);

impl Clipboard {
    pub(super) fn write_text(&mut self, text: String) -> Result<(), ClipboardError> {
        if self.0.is_none() {
            self.0 = Some(arboard::Clipboard::new().map_err(|_| ClipboardError::Unavailable)?);
        }
        self.0.as_mut().unwrap().set_text(text).map_err(|error| {
            if matches!(error, arboard::Error::ClipboardNotSupported) {
                ClipboardError::Unavailable
            } else {
                ClipboardError::WriteFailed
            }
        })
    }
}
