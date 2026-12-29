use super::{ClipboardError as Error, ClipboardOperation as Operation, ClipboardValue as Value};
use crate::CLIPBOARD_MAX_BYTES;
use objc2::{ClassType, rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSData, NSString};

#[derive(Default)]
pub(super) struct Clipboard;

impl Clipboard {
    pub(super) fn execute(&mut self, operation: Operation) -> Result<Value, Error> {
        objc2::rc::autoreleasepool(|_| {
            objc2::exception::catch(|| {
                // The server may return nil in a sandbox or without a desktop session.
                let pasteboard: Option<Retained<NSPasteboard>> =
                    unsafe { objc2::msg_send![NSPasteboard::class(), generalPasteboard] };
                execute(&pasteboard.ok_or(Error::Unavailable)?, operation)
            })
            .map_err(|_| Error::Unavailable)?
        })
    }
}

fn pasteboard_type(mime: &str) -> Retained<NSString> {
    NSString::from_str(match mime {
        "text/plain" | "text/plain;charset=utf-8" => "public.utf8-plain-text",
        "text/html" => "public.html",
        "image/png" => "public.png",
        "image/tiff" => "public.tiff",
        "image/jpeg" => "public.jpeg",
        "application/pdf" => "com.adobe.pdf",
        "application/json" => "public.json",
        _ => mime,
    })
}

fn execute(board: &NSPasteboard, operation: Operation) -> Result<Value, Error> {
    let item = match operation {
        Operation::ReadText => {
            let text = board
                .stringForType(unsafe { NSPasteboardTypeString })
                .map(|value| value.to_string());
            if text.as_ref().is_some_and(|s| s.len() > CLIPBOARD_MAX_BYTES) {
                return Err(Error::LimitExceeded);
            }
            return Ok(Value::Text(text));
        }
        Operation::Read(mime) => {
            let data = board.dataForType(&pasteboard_type(&mime));
            if data.as_ref().is_some_and(|d| d.len() > CLIPBOARD_MAX_BYTES) {
                return Err(Error::LimitExceeded);
            }
            return Ok(Value::Bytes(data.map(|d| d.to_vec())));
        }
        Operation::WriteText(text) => {
            let item = NSPasteboardItem::new();
            if !item.setString_forType(&NSString::from_str(&text), unsafe {
                NSPasteboardTypeString
            }) {
                return Err(Error::WriteFailed);
            }
            item
        }
        Operation::Write(entries) => {
            let item = NSPasteboardItem::new();
            for (mime, data) in entries {
                if !item.setData_forType(&NSData::with_bytes(&data), &pasteboard_type(&mime)) {
                    return Err(Error::WriteFailed);
                }
            }
            item
        }
    };
    let writable: &ProtocolObject<dyn NSPasteboardWriting> = ProtocolObject::from_ref(&*item);
    let objects = NSArray::from_slice(&[writable]);
    board.clearContents();
    if !board.writeObjects(&objects) {
        return Err(Error::WriteFailed);
    }
    Ok(Value::Written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a macOS pasteboard service"]
    fn native_pasteboard_preserves_selected_text() {
        objc2::rc::autoreleasepool(|_| {
            let board = NSPasteboard::pasteboardWithUniqueName();
            let text = "selected\ttext\nUnicode: e\u{301} 中文\n";
            execute(&board, Operation::WriteText(text.into())).unwrap();
            assert_eq!(
                execute(&board, Operation::ReadText).unwrap(),
                Value::Text(Some(text.into()))
            );
            board.clearContents();
        });
    }
}
