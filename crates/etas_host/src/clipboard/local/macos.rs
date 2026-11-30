use super::ClipboardError;
use objc2::{ClassType, rc::Retained};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

#[derive(Default)]
pub(super) struct Clipboard;

impl Clipboard {
    pub(super) fn write_text(&mut self, text: String) -> Result<(), ClipboardError> {
        objc2::rc::autoreleasepool(|_| {
            objc2::exception::catch(|| {
                // The server may return nil in a sandbox or without a desktop session.
                let pasteboard: Option<Retained<NSPasteboard>> =
                    unsafe { objc2::msg_send![NSPasteboard::class(), generalPasteboard] };
                let pasteboard = pasteboard.ok_or(ClipboardError::Unavailable)?;
                write(&pasteboard, &text)
            })
            .map_err(|_| ClipboardError::Unavailable)?
        })
    }
}

fn write(pasteboard: &NSPasteboard, text: &str) -> Result<(), ClipboardError> {
    let text = NSString::from_str(text);
    pasteboard.clearContents();
    if pasteboard.setString_forType(&text, unsafe { NSPasteboardTypeString }) {
        Ok(())
    } else {
        Err(ClipboardError::WriteFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a macOS pasteboard service"]
    fn native_pasteboard_preserves_selected_text() {
        objc2::rc::autoreleasepool(|_| {
            // A private OS pasteboard tests the real API without replacing user data.
            let pasteboard = NSPasteboard::pasteboardWithUniqueName();
            let text = "selected\ttext\nUnicode: e\u{301} 中文\n";
            write(&pasteboard, text).unwrap();
            let actual = pasteboard
                .stringForType(unsafe { NSPasteboardTypeString })
                .unwrap();
            assert_eq!(actual.to_string(), text);
            pasteboard.clearContents();
        });
    }
}
