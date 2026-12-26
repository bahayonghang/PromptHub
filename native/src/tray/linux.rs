//! StatusNotifierItem and its DBusMenu share a single session-bus connection.
//! Only the tray pump keeps a strong reference to the live Session.
use std::{
    collections::HashMap,
    io::Cursor,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use futures_lite::{StreamExt, future};
use prompthub_core::{error::AppError, services::window::tray_menu_labels};
use tokio::sync::Notify;
use zbus::{
    Proxy, fdo,
    object_server::SignalEmitter,
    proxy::{Builder, CacheProperties, OwnerChangedStream},
    zvariant::{ObjectPath, Value},
};

use super::{EXIT, SHOW, Session, unavailable};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/Menu";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

type Properties = HashMap<&'static str, Value<'static>>;
type Layout = (i32, Properties, Vec<Value<'static>>);

#[derive(Clone, Default)]
struct Menu {
    session: Arc<Mutex<Weak<Session>>>,
    revision: Arc<AtomicU32>,
}

impl Menu {
    fn bind(&self, session: &Arc<Session>) {
        *self.session.lock().unwrap() = Arc::downgrade(session);
    }

    fn select(&self, id: i32) -> fdo::Result<()> {
        let session = self
            .session
            .lock()
            .unwrap()
            .upgrade()
            .ok_or_else(|| fdo::Error::Failed("The PromptHub tray is disconnected".into()))?;
        session.select(id);
        Ok(())
    }

    fn properties(&self, id: i32, names: &[&str]) -> fdo::Result<Properties> {
        let mut props = HashMap::new();
        if id == 0 {
            props.insert("children-display", Value::from("submenu"));
        } else {
            let entries = match self.session.lock().unwrap().upgrade() {
                Some(session) => session.menu(),
                None => {
                    // The host can request the menu during registration, before
                    // the tray worker has received its first language.
                    let (show, exit) = tray_menu_labels("en");
                    [(SHOW, show), (EXIT, exit)]
                }
            };
            let (_, label) = entries
                .into_iter()
                .find(|(command, _)| *command == id)
                .ok_or_else(|| fdo::Error::InvalidArgs("Unknown menu item".into()))?;
            props.insert("label", Value::from(label));
            props.insert("enabled", Value::from(true));
            props.insert("visible", Value::from(true));
        }
        if !names.is_empty() {
            props.retain(|key, _| names.contains(key));
        }
        Ok(props)
    }
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    fn get_layout(&self, parent: i32, depth: i32, names: Vec<&str>) -> fdo::Result<(u32, Layout)> {
        let mut children = Vec::new();
        if parent == 0 && depth != 0 {
            for id in [SHOW, EXIT] {
                let row: Layout = (id, self.properties(id, &names)?, vec![]);
                children.push(Value::new(row));
            }
        }
        let layout = (parent, self.properties(parent, &names)?, children);
        Ok((self.revision.load(Ordering::Acquire), layout))
    }

    fn get_group_properties(&self, ids: Vec<i32>, names: Vec<&str>) -> Vec<(i32, Properties)> {
        let all = [0, SHOW, EXIT];
        let ids = if ids.is_empty() { &all[..] } else { &ids };
        ids.iter()
            .filter_map(|&id| Some((id, self.properties(id, &names).ok()?)))
            .collect()
    }

    fn get_property(&self, id: i32, name: &str) -> fdo::Result<Value<'static>> {
        self.properties(id, &[name])?
            .remove(name)
            .ok_or_else(|| fdo::Error::UnknownProperty(name.into()))
    }

    fn event(&self, id: i32, event: &str, _data: Value<'_>, _time: u32) -> fdo::Result<()> {
        if !matches!(id, 0 | SHOW | EXIT) {
            return Err(fdo::Error::InvalidArgs("Unknown menu item".into()));
        }
        if event == "clicked" && id != 0 {
            self.select(id)?;
        }
        Ok(())
    }

    fn event_group(&self, events: Vec<(i32, &str, Value<'_>, u32)>) -> Vec<i32> {
        events
            .into_iter()
            .filter_map(|(id, event, data, time)| {
                self.event(id, event, data, time).err().map(|_| id)
            })
            .collect()
    }

    fn about_to_show(&self, id: i32) -> fdo::Result<bool> {
        // Our menu has no lazy submenus. Language changes already invalidate it.
        match id {
            0 | SHOW | EXIT => Ok(false),
            _ => Err(fdo::Error::InvalidArgs("Unknown menu item".into())),
        }
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        let invalid = ids
            .into_iter()
            .filter(|id| self.about_to_show(*id).is_err());
        (vec![], invalid.collect())
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

struct Item {
    menu: Menu,
    icons: [(i32, i32, Vec<u8>); 1],
}

impl Item {
    fn new(menu: Menu) -> Result<Self, AppError> {
        // AppImages need not have a theme icon installed. SNI uses network
        // byte order ARGB rather than the RGBA stored in our application PNG.
        let icon = include_bytes!("../../../src-tauri/icons/32x32.png");
        let mut reader = png::Decoder::new(Cursor::new(icon))
            .read_info()
            .map_err(|_| unavailable())?;
        let mut pixels = vec![0; 32 * 32 * 4];
        let info = reader.next_frame(&mut pixels).map_err(|_| unavailable())?;
        if info.color_type != png::ColorType::Rgba || info.buffer_size() != pixels.len() {
            return Err(unavailable());
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.rotate_right(1);
        }
        Ok(Self {
            menu,
            icons: [(32, 32, pixels)],
        })
    }
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "prompthub"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "PromptHub"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> &[(i32, i32, Vec<u8>)] {
        &self.icons
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str(MENU_PATH).unwrap()
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    fn activate(&self, _x: i32, _y: i32) -> fdo::Result<()> {
        self.menu.select(SHOW)
    }
}

struct Registration {
    watcher: Proxy<'static>,
    service: String,
}

impl Registration {
    async fn active(&self) -> zbus::Result<bool> {
        if !self
            .watcher
            .get_property::<bool>("IsStatusNotifierHostRegistered")
            .await?
        {
            return Ok(false);
        }
        let items: Vec<String> = self
            .watcher
            .get_property("RegisteredStatusNotifierItems")
            .await?;
        let unique = self.watcher.connection().unique_name().unwrap().as_str();
        Ok(items.iter().any(|item| {
            let name = item.strip_suffix(ITEM_PATH).unwrap_or(item);
            name == self.service || name == unique
        }))
    }

    async fn register(menu: Menu, item: Item) -> zbus::Result<(Self, OwnerChangedStream<'static>)> {
        let service = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        let bus = zbus::connection::Builder::session()?
            .method_timeout(Duration::from_secs(2))
            .name(service.as_str())?
            .serve_at(ITEM_PATH, item)?
            .serve_at(MENU_PATH, menu)?
            .build()
            .await?;
        let watcher = Builder::<Proxy>::new(&bus)
            .destination(WATCHER)?
            .path("/StatusNotifierWatcher")?
            .interface(WATCHER)?
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        // Subscribe before registering so a watcher restart cannot be lost
        // between success and the first iteration of the pump.
        let changes = watcher.receive_owner_changed().await?;
        if !watcher
            .get_property::<bool>("IsStatusNotifierHostRegistered")
            .await?
        {
            return Err(zbus::Error::Unsupported);
        }
        let mut added = watcher
            .receive_signal("StatusNotifierItemRegistered")
            .await?;
        watcher
            .call::<_, _, ()>("RegisterStatusNotifierItem", &(service.as_str(),))
            .await?;
        let registered = Self { watcher, service };
        // Some shells acknowledge before exporting the item to the panel.
        while !registered.active().await? {
            added.next().await.ok_or(zbus::Error::InvalidReply)?;
        }
        Ok((registered, changes))
    }

    async fn run(
        self,
        mut changes: OwnerChangedStream<'static>,
        session: Arc<Session>,
        menu: Menu,
        wake: Arc<Notify>,
    ) {
        let bus = self.watcher.connection();
        let Ok(emitter) = SignalEmitter::new(bus, MENU_PATH) else {
            return;
        };
        menu.bind(&session);
        let refresh = async {
            loop {
                if session.control.stopping.load(Ordering::Acquire) {
                    break;
                }
                let revision = menu.revision.fetch_add(1, Ordering::Release) + 1;
                if Menu::layout_updated(&emitter, revision, 0).await.is_err() {
                    break;
                }
                wake.notified().await;
            }
        };
        let monitor = async {
            loop {
                async_io::Timer::after(Duration::from_secs(2)).await;
                if !matches!(self.active().await, Ok(true)) {
                    break;
                }
            }
        };
        let lost = async {
            changes.next().await;
        };
        future::or(refresh, future::or(lost, monitor)).await;
    }
}

pub(super) fn install() -> Result<(impl Fn(), impl FnOnce(Session)), AppError> {
    let menu = Menu::default();
    let item = Item::new(menu.clone())?;
    let (registered, changes) = future::block_on(future::or(
        Registration::register(menu.clone(), item),
        async {
            async_io::Timer::after(Duration::from_secs(3)).await;
            Err(zbus::Error::InvalidReply)
        },
    ))
    .map_err(|_| unavailable())?;
    let wake = Arc::new(Notify::new());
    let signal = wake.clone();
    Ok((
        move || signal.notify_one(),
        move |session| future::block_on(registered.run(changes, Arc::new(session), menu, wake)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::{Control, Event};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn notifier_actions_follow_live_language_and_disconnect_on_session_loss() {
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let session = Arc::new(Session {
            control: Arc::new(Control {
                stopping: AtomicBool::new(false),
                language: Mutex::new("en"),
            }),
            sender,
        });
        let menu = Menu::default();
        menu.bind(&session);
        let item = Item::new(menu.clone()).unwrap();
        item.activate(10, 20).unwrap();
        assert_eq!(receiver.try_recv().unwrap(), Event::Show);
        let (_, root) = menu.get_layout(0, -1, vec![]).unwrap();
        assert_eq!(root.2.len(), 2);
        assert_eq!(root.2[0].value_signature().to_string(), "(ia{sv}av)");
        *session.control.language.lock().unwrap() = "fr";
        assert_eq!(
            menu.get_property(EXIT, "label").unwrap(),
            Value::from("Quitter")
        );
        menu.event(EXIT, "hovered", Value::from(0), 0).unwrap();
        menu.event(EXIT, "clicked", Value::from(0), 0).unwrap();
        assert_eq!(receiver.try_recv().unwrap(), Event::Exit);
        drop(session);
        assert_eq!(receiver.try_recv().unwrap(), Event::Unavailable);
        assert!(item.activate(0, 0).is_err());
    }
}
