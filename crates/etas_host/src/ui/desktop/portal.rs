//! The file chooser returns a path, never a file descriptor or an authority.
//! Dialog waits are cancellable and do not run on the window event thread.
use super::super::{Error, Operation, V, Value, id, option, platform};
use crate::{WorkspacePathRef, WorkspaceRegionId, WorkspaceRegionRegistry, WorkspaceRoot};
use Error::{Denied, InvalidInput, LimitExceeded, Platform, Unsupported};
use futures_util::StreamExt;
use std::{
    collections::HashMap,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use zbus::{
    Connection, Proxy,
    zvariant::{OwnedObjectPath, OwnedValue, Value as Variant},
};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";
const NOTIFICATIONS: &str = "org.freedesktop.Notifications";

fn failure(error: zbus::Error) -> Error {
    match error {
        zbus::Error::MethodError(name, _, _) => match name.as_str() {
            "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner"
            | "org.freedesktop.DBus.Error.UnknownMethod"
            | "org.freedesktop.DBus.Error.UnknownInterface" => Unsupported,
            "org.freedesktop.DBus.Error.AccessDenied"
            | "org.freedesktop.portal.Error.NotAllowed" => Denied,
            _ => Platform,
        },
        zbus::Error::InterfaceNotFound => Unsupported,
        _ => Platform,
    }
}

pub(super) async fn dialogs_available() -> bool {
    tokio::time::timeout(Duration::from_secs(2), async {
        let bus = Connection::session().await.ok()?;
        let proxy = Proxy::new(&bus, PORTAL, PATH, CHOOSER).await.ok()?;
        proxy.get_property::<u32>("version").await.ok()
    })
    .await
    .is_ok_and(|v| v.is_some_and(|version| version > 0))
}

pub(super) async fn external(
    op: Operation,
    args: Vec<V>,
    regions: Arc<WorkspaceRegionRegistry>,
) -> Result<V, Error> {
    match (op, args.as_slice()) {
        (Operation::Show, [_, options]) => notify(options).await,
        (
            Operation::OpenFileDialog | Operation::SaveFileDialog,
            [_, root, options, V::String(region)],
        ) => {
            let directory = Directory::bind(root, region, &regions)?;
            let save = op == Operation::SaveFileDialog;
            let Some(uri) = choose(&directory, options, save).await? else {
                return Ok(option(None));
            };
            directory.selection(root, &uri, save)
        }
        _ => Err(InvalidInput),
    }
}

fn string(value: &V, limit: usize) -> Result<&str, Error> {
    let s = value.text()?;
    if s.contains('\0') {
        return Err(InvalidInput);
    }
    if s.len() > limit {
        return Err(LimitExceeded);
    }
    Ok(s)
}

async fn notify(options: &V) -> Result<V, Error> {
    let title = string(options.field("title")?, 1024)?;
    // Notification daemons can interpret markup. Treat even link-looking
    // input as plain text and never expose a response action.
    let body = string(options.field("body")?, 16384)?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let connection = Connection::session().await.map_err(|_| Unsupported)?;
    let proxy = Proxy::new(
        &connection,
        NOTIFICATIONS,
        "/org/freedesktop/Notifications",
        NOTIFICATIONS,
    )
    .await
    .map_err(failure)?;
    let actions = Vec::<&str>::new();
    let hints = HashMap::<&str, Variant<'_>>::new();
    let _: u32 = proxy
        .call(
            "Notify",
            &("Etas", 0u32, "", title, body, actions, hints, -1i32),
        )
        .await
        .map_err(failure)?;
    Ok(V::Unit)
}

struct Directory {
    // The capability-relative root also confines intermediate symlinks.
    bound: WorkspaceRoot,
    relative: PathBuf,
}

impl Directory {
    fn bind(root: &V, region: &str, regions: &WorkspaceRegionRegistry) -> Result<Self, Error> {
        let region = WorkspaceRegionId::new(region).map_err(|_| Denied)?;
        let relative = platform::relative(root)?;
        let base = regions
            .bind_directory(&WorkspacePathRef::new(region, &relative).map_err(|_| InvalidInput)?)
            .map_err(|_| Denied)?;
        let bound = if relative == Path::new(".") {
            base.root
        } else {
            base.root.open_child(&relative).map_err(|_| Denied)?
        };
        Ok(Self { bound, relative })
    }

    fn selection(&self, root: &V, uri: &str, save: bool) -> Result<V, Error> {
        let url = url::Url::parse(uri).map_err(|_| InvalidInput)?;
        if url.scheme() != "file"
            || url.host().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || uri.contains(['\r', '\n', '\0', '\\'])
        {
            return Err(Denied);
        }
        let path = url.to_file_path().map_err(|_| Denied)?;
        let candidate = path
            .strip_prefix(self.bound.display_path())
            .map_err(|_| Denied)?;
        let relative =
            crate::sandbox::workspace::normalize_relative(candidate).map_err(|_| Denied)?;
        // No file is read, opened or created. Never accept dangling links
        // as fresh save targets. A new name requires a confined parent.
        match self.bound.directory().symlink_metadata(&relative) {
            Ok(meta) if meta.is_file() => {}
            Err(error) if save && error.kind() == std::io::ErrorKind::NotFound => {
                self.bound
                    .resolve_for_create(&relative)
                    .map_err(|_| Denied)?;
            }
            _ => return Err(Denied),
        }
        platform::selection(root, &self.relative.join(relative))
    }
}

struct ActiveRequest(Option<Proxy<'static>>);
impl Drop for ActiveRequest {
    fn drop(&mut self) {
        if let Some(proxy) = self.0.take() {
            let conn = proxy.connection().clone();
            conn.executor()
                .spawn(
                    async move {
                        let _ = proxy.call_noreply("Close", &()).await;
                    },
                    "close UI dialog",
                )
                .detach();
        }
    }
}

async fn choose(directory: &Directory, options: &V, save: bool) -> Result<Option<String>, Error> {
    let title = string(options.field("title")?, 1024)?;
    let extensions = options.field("extensions")?.list()?;
    if extensions.len() > 128 {
        return Err(LimitExceeded);
    }
    let mut patterns = Vec::with_capacity(extensions.len());
    for ext in extensions {
        let ext = string(ext, 128)?.trim_start_matches('.');
        if ext.is_empty()
            || !ext
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_'))
        {
            return Err(InvalidInput);
        }
        patterns.push((0u32, format!("*.{ext}")));
    }
    let token = format!("etas_{}", id());
    let mut params = HashMap::<&str, Variant<'_>>::new();
    params.insert("handle_token", Variant::from(token.as_str()));
    if !patterns.is_empty() {
        params.insert("filters", Variant::from(vec![("Files", patterns)]));
    }
    let mut folder = directory
        .bound
        .display_path()
        .as_os_str()
        .as_bytes()
        .to_vec();
    folder.push(0);
    params.insert("current_folder", Variant::from(folder));
    if save && let Some(name) = options.field("suggested_name")?.option()? {
        let name = string(name, 255)?;
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
            return Err(InvalidInput);
        }
        params.insert("current_name", Variant::from(name));
    }
    let connection = Connection::session().await.map_err(|_| Unsupported)?;
    let chooser = Proxy::new(&connection, PORTAL, PATH, CHOOSER)
        .await
        .map_err(failure)?;
    let sender = connection
        .unique_name()
        .ok_or(Platform)?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let expected = format!("{PATH}/request/{sender}/{token}");
    // Subscribe before dispatch so an immediate cancellation cannot be lost.
    let request = Proxy::new_owned(connection.clone(), PORTAL, expected.clone(), REQUEST)
        .await
        .map_err(failure)?;
    let mut replies = request.receive_signal("Response").await.map_err(failure)?;
    let mut pending = ActiveRequest(Some(request));
    let method = if save { "SaveFile" } else { "OpenFile" };
    let path: OwnedObjectPath = chooser
        .call(method, &("", title, params))
        .await
        .map_err(failure)?;
    if path.as_str() != expected {
        return Err(Platform);
    }
    let message = replies.next().await.ok_or(Platform)?;
    pending.0 = None;
    let (status, mut values): (u32, HashMap<String, OwnedValue>) =
        message.body().deserialize().map_err(|_| Platform)?;
    match status {
        1 => Ok(None),
        0 => {
            let mut uris = Vec::<String>::try_from(values.remove("uris").ok_or(Platform)?)
                .map_err(|_| Platform)?;
            if uris.len() != 1 {
                return Err(Platform);
            }
            Ok(uris.pop())
        }
        _ => Err(Platform),
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::{record, variant};
    use super::*;
    use crate::TestWorkspace;

    #[test]
    fn chooser_confines_paths_without_creating_or_granting_files() -> Result<(), Error> {
        let fixture = TestWorkspace::create("ui-chooser").unwrap();
        let files = fixture.path().join("files");
        std::fs::create_dir(&files).unwrap();
        let region = WorkspaceRegionId::new("project.Files").unwrap();
        let mut registry = WorkspaceRegionRegistry::default();
        registry.insert(region, fixture.root().unwrap()).unwrap();
        let root = record([("relative", V::String("files".into()))]);
        let directory = Directory::bind(&root, "project.Files", &registry)?;
        let target = files.join("image names.png");
        let uri = url::Url::from_file_path(&target).unwrap();
        let path = directory.selection(&root, uri.as_str(), true)?;
        assert_eq!(
            path.option()?.unwrap().field("relative")?.text()?,
            "files/image names.png"
        );
        assert!(!target.exists());
        let outside = url::Url::from_file_path(fixture.path().join("other")).unwrap();
        assert_eq!(
            directory.selection(&root, outside.as_str(), true),
            Err(Denied)
        );
        std::os::unix::fs::symlink(fixture.path(), files.join("alias")).unwrap();
        let link = url::Url::from_file_path(files.join("alias/other")).unwrap();
        assert_eq!(directory.selection(&root, link.as_str(), true), Err(Denied));
        Ok(())
    }

    // Offline from the Core checkout: /usr/bin/python3 scripts/ui_portal_check.py
    #[tokio::test]
    #[ignore = "requires scripts/ui_portal_check.py and its private D-Bus session"]
    async fn isolated_session() -> Result<(), Error> {
        assert_eq!(
            std::env::var("ETAS_TEST_UI_BUS").expect("run scripts/ui_portal_check.py"),
            std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap()
        );
        assert!(dialogs_available().await);
        let fixture = TestWorkspace::create("ui-portal").unwrap();
        let region = WorkspaceRegionId::new("project.Files").unwrap();
        let mut registry = WorkspaceRegionRegistry::default();
        registry.insert(region, fixture.root().unwrap()).unwrap();
        let registry = Arc::new(registry);
        let root = record([("relative", V::String(".".into()))]);
        let options = record([
            ("title", V::String("pick".into())),
            ("extensions", V::List(vec![V::String("txt".into())])),
            (
                "suggested_name",
                variant("Some", vec![V::String("hello.txt".into())]),
            ),
        ]);
        let args = vec![V::Unit, root, options, V::String("project.Files".into())];
        let selected = external(Operation::SaveFileDialog, args.clone(), registry.clone()).await?;
        assert_eq!(
            selected.option()?.unwrap().field("relative")?.text()?,
            "hello.txt"
        );
        assert!(!fixture.path().join("hello.txt").exists());
        assert_eq!(
            external(Operation::OpenFileDialog, args.clone(), registry.clone()).await?,
            option(None)
        );
        let pending = external(Operation::OpenFileDialog, args, registry.clone());
        assert!(
            tokio::time::timeout(Duration::from_millis(250), pending)
                .await
                .is_err()
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        let note = record([
            ("title", V::String("demo".into())),
            ("body", V::String("test <markup>".into())),
        ]);
        external(Operation::Show, vec![V::Unit, note], registry).await?;
        Ok(())
    }
}
