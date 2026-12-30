use super::{
    events::{Mailbox, Metrics},
    *,
};
use Error::*;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

pub(super) struct Options {
    pub title: String,
    pub width: f32,
    pub height: f32,
    pub min: Option<(f32, f32)>,
    pub max: Option<(f32, f32)>,
    pub decorated: bool,
    pub resizable: bool,
    pub fullscreen: bool,
}
impl Options {
    pub fn parse(v: &V) -> Result<Self, Error> {
        fn extent(v: &V) -> Result<(f32, f32), Error> {
            let (w, h) = (v.field("width")?.number()?, v.field("height")?.number()?);
            if w <= 0. || h <= 0. {
                return Err(InvalidInput);
            }
            if w > 8192. || h > 8192. {
                return Err(LimitExceeded);
            }
            Ok((w, h))
        }
        let (width, height) = extent(v)?;
        let title = v.field("title")?.text()?;
        if title.contains('\0') {
            return Err(InvalidInput);
        }
        if title.len() > 4096 {
            return Err(LimitExceeded);
        }
        let min = v.field("min")?.option()?.map(extent).transpose()?;
        let max = v.field("max")?.option()?.map(extent).transpose()?;
        if min.is_some_and(|(x, y)| width < x || height < y)
            || max.is_some_and(|(x, y)| width > x || height > y)
        {
            return Err(InvalidInput);
        }
        Ok(Self {
            title: title.into(),
            width,
            height,
            min,
            max,
            decorated: v.field("decorated")?.boolean()?,
            resizable: v.field("resizable")?.boolean()?,
            fullscreen: v.field("fullscreen")?.boolean()?,
        })
    }
    fn metrics(&self) -> Metrics {
        Metrics {
            width: self.width.round().max(1.) as u32,
            height: self.height.round().max(1.) as u32,
            scale: 1.,
        }
    }
}
pub(super) struct Session {
    pub key: u64,
    pub waker: u64,
    pub mailbox: Arc<Mailbox>,
    clock: Arc<Clock>,
    #[cfg(all(feature = "desktop", target_os = "linux"))]
    desktop: Option<desktop::Port>,
    #[cfg(feature = "graphics")]
    pub(super) resources: Arc<Mutex<render::Resources>>,
    pub(super) pending: Mutex<Option<PendingFrame>>,
    windows: Mutex<HashSet<u64>>,
    pub virtual_platform: Mutex<platform::Virtual>,
    pub(super) pixels: Mutex<HashMap<u64, Vec<u32>>>,
}
impl Session {
    pub fn open(
        headless: bool,
        clock: Arc<Clock>,
        _regions: Arc<crate::WorkspaceRegionRegistry>,
    ) -> Result<Self, Error> {
        #[cfg(not(all(feature = "desktop", target_os = "linux")))]
        if !headless {
            return Err(Unsupported);
        }
        // A waker is transferable across tasks. Its token must not be
        // predictable from the public WindowId of an unrelated application.
        let mut witness = [0; 8];
        getrandom::fill(&mut witness).map_err(|_| Platform)?;
        Ok(Self {
            key: id(),
            waker: u64::from_ne_bytes(witness),
            mailbox: Arc::default(),
            clock,
            #[cfg(all(feature = "desktop", target_os = "linux"))]
            desktop: if headless {
                None
            } else {
                Some(desktop::Port::connect(_regions)?)
            },
            #[cfg(feature = "graphics")]
            resources: Arc::default(),
            pending: Mutex::default(),
            windows: Mutex::default(),
            virtual_platform: Mutex::default(),
            pixels: Mutex::default(),
        })
    }
    pub fn handle(&self) -> V {
        record([
            ("endpoint", V::UInt(self.key.into())),
            ("wake", record([("endpoint", V::UInt(self.waker.into()))])),
        ])
    }
    pub fn revoke(&self) -> Result<Option<tokio::sync::oneshot::Receiver<()>>, Error> {
        self.mailbox.close();
        #[cfg(all(feature = "desktop", target_os = "linux"))]
        if let Some(port) = &self.desktop {
            return port.close(self.key).map(Some);
        }
        Ok(None)
    }
    pub fn wake(&self) -> Result<(), Error> {
        self.mailbox.send(None, "Wake", None)
    }
    pub async fn request(
        &self,
        op: Operation,
        key: u64,
        mut args: Vec<V>,
        _owned_layout: bool,
    ) -> Result<V, Error> {
        use Operation::*;
        match op {
            OpenWindow | Capabilities | Monitors | Appearance | NextEvent | CreateImage | Fonts
            | LoadFont | LayoutText | OpenFileDialog | SaveFileDialog | Show => {
                if self.key != key {
                    return Err(WrongOwner);
                }
            }
            UpdateImage | CloseImage => {}
            _ => {
                if !self.windows.lock().unwrap().contains(&key) {
                    return Err(WrongOwner);
                }
                if self.mailbox.metrics(key).is_err() {
                    return if op == CloseWindow {
                        Ok(V::Unit)
                    } else {
                        Err(Closed)
                    };
                }
            }
        }
        let arg = || args.get(1).ok_or(InvalidInput);
        match op {
            NextEvent => {
                let timeout = arg()?
                    .option()?
                    .map(|v| v.field("millis")?.uint().map(Duration::from_millis))
                    .transpose()?;
                return self.mailbox.next(&self.clock, timeout).await;
            }
            RequestFrame | RequestFrameAt => {
                let delay = if op == RequestFrameAt {
                    let at = arg()?;
                    let (domain, millis) = self.clock.now();
                    if at.field("domain")?.text()? != domain {
                        return Err(InvalidInput);
                    }
                    let V::UInt(target) = at.field("millis")? else {
                        return Err(InvalidInput);
                    };
                    Duration::from_millis(
                        target
                            .saturating_sub(millis)
                            .try_into()
                            .map_err(|_| InvalidInput)?,
                    )
                } else {
                    Duration::ZERO
                };
                self.mailbox.frame(key, delay)?;
                return Ok(V::Unit);
            }
            OpenWindow => {
                let options = Options::parse(arg()?)?;
                // Retired window identities support idempotent close. Keep
                // this lifetime index bounded even for very long sessions.
                if self.windows.lock().unwrap().len() >= 65536 {
                    return Err(LimitExceeded);
                }
                let window = id();
                #[cfg(all(feature = "desktop", target_os = "linux"))]
                if let Some(port) = &self.desktop {
                    port.open(self.key, window, options, self.mailbox.clone())
                        .await?;
                } else {
                    self.mailbox.register(window, options.metrics())?;
                }
                #[cfg(not(all(feature = "desktop", target_os = "linux")))]
                self.mailbox.register(window, options.metrics())?;
                self.windows.lock().unwrap().insert(window);
                return Ok(record([
                    ("endpoint", V::UInt(window.into())),
                    ("identity", identity(window)),
                ]));
            }
            Present => {
                let metrics = self.mailbox.surface(key)?;
                metrics.check(arg()?)?;
                #[cfg(not(feature = "graphics"))]
                return Err(Unsupported);
                #[cfg(feature = "graphics")]
                {
                    let frame = args.swap_remove(1);
                    let resources = self.resources.clone();
                    let data = tokio::task::spawn_blocking(move || {
                        resources.lock().unwrap().present(
                            &frame,
                            (metrics.width, metrics.height),
                            metrics.scale,
                        )
                    })
                    .await
                    .map_err(|_| Platform)??;
                    if self.mailbox.metrics(key)? != metrics {
                        return Err(SurfaceLost);
                    }
                    #[cfg(all(feature = "desktop", target_os = "linux"))]
                    if let Some(port) = &self.desktop {
                        port.present(key, metrics, data).await?;
                        return Ok(V::Unit);
                    }
                    self.pixels.lock().unwrap().insert(key, data);
                    return Ok(V::Unit);
                }
            }
            CreateImage | UpdateImage | CloseImage | Fonts | LoadFont | LayoutText => {
                #[cfg(not(feature = "graphics"))]
                return Err(Unsupported);
                #[cfg(feature = "graphics")]
                {
                    let resources = self.resources.clone();
                    return tokio::task::spawn_blocking(move || {
                        resources.lock().unwrap().call(op, &args, _owned_layout)
                    })
                    .await
                    .map_err(|_| Platform)?;
                }
            }
            _ => {}
        }
        #[cfg(all(feature = "desktop", target_os = "linux"))]
        if let Some(port) = &self.desktop {
            return port.request(op, key, args).await;
        }
        match op {
            Metrics => Ok(self.mailbox.metrics(key)?.value()),
            Configure => {
                self.mailbox
                    .resize(key, Options::parse(arg()?)?.metrics())?;
                Ok(V::Unit)
            }
            CloseWindow => {
                self.mailbox.remove(key);
                self.pixels.lock().unwrap().remove(&key);
                self.virtual_platform.lock().unwrap().remove(key);
                Ok(V::Unit)
            }
            _ => self
                .virtual_platform
                .lock()
                .unwrap()
                .request(op, key, &args),
        }
    }
}
