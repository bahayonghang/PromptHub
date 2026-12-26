#[path = "../src/tray.rs"]
pub mod tray;

use std::sync::mpsc;
use tokio::sync::mpsc::{error::TryRecvError, unbounded_channel};
use tray::{Event, Session, Tray};

#[test]
fn registration_denial_is_not_reported_as_an_active_then_lost_tray() {
    let (events, mut receiver) = unbounded_channel();
    let result = Tray::with_backend::<fn(), fn(Session)>("en", events, || {
        Err(prompthub_core::error::AppError::capability_unavailable(
            "Tray registration denied",
        ))
    });
    let Err(error) = result else {
        panic!("failed install left a live tray");
    };
    assert_eq!(error.code_str(), "CAPABILITY_UNAVAILABLE");
    assert_eq!(receiver.try_recv(), Err(TryRecvError::Disconnected));
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
#[test]
fn unsupported_platform_never_offers_a_hide_route() {
    let (events, _receiver) = unbounded_channel();
    let Err(error) = Tray::start("en", events) else {
        panic!("unsupported platform offered a live tray");
    };
    assert_eq!(error.code_str(), "CAPABILITY_UNAVAILABLE");
}

#[test]
fn every_menu_reads_the_current_locale_and_dispatches_the_selected_action() {
    let (events, mut receiver) = unbounded_channel();
    let (open, requests) = mpsc::channel::<Option<Option<usize>>>();
    let (menus, reply) = mpsc::channel();
    let wake = open.clone();
    let tray = Tray::with_backend("zh", events, move || {
        Ok((
            move || {
                let _ = wake.send(None);
            },
            move |session: Session| {
                while let Ok(Some(choice)) = requests.recv() {
                    let menu = session.menu();
                    if let Some(index) = choice {
                        let (id, _) = menu[index];
                        session.select(id);
                    } else {
                        session.select(0); // TrackPopupMenu was dismissed.
                    }
                    menus.send(menu.map(|(_, label)| label)).unwrap();
                }
            },
        ))
    })
    .unwrap();
    for (language, show, exit) in [
        (None, "显示 PromptHub", "退出"),
        (Some("zh-TW"), "顯示 PromptHub", "結束"),
        (Some("ja"), "PromptHub を表示", "終了"),
        (Some("fr"), "Afficher PromptHub", "Quitter"),
        (Some("de"), "PromptHub anzeigen", "Beenden"),
        (Some("es"), "Mostrar PromptHub", "Salir"),
        (Some("en"), "Show PromptHub", "Exit"),
        (Some("unknown"), "Show PromptHub", "Exit"),
    ] {
        if let Some(language) = language {
            tray.language(language);
        }
        for choice in [None, Some(0usize), Some(1)] {
            open.send(Some(choice)).unwrap();
            assert_eq!(reply.recv().unwrap(), [show, exit]);
        }
        assert_eq!(receiver.try_recv(), Ok(Event::Show));
        assert_eq!(receiver.try_recv(), Ok(Event::Exit));
        assert_eq!(receiver.try_recv(), Err(TryRecvError::Empty));
    }
    drop(tray);
    assert_eq!(receiver.try_recv(), Err(TryRecvError::Disconnected));
}

#[test]
fn losing_a_live_tray_requests_restore_once_but_dropping_it_just_drains_the_pump() {
    for loss in [true, false] {
        let (events, mut receiver) = unbounded_channel();
        let (stop, pump) = mpsc::channel();
        let interrupt = stop.clone();
        let (done, cleanup) = mpsc::channel();
        let tray = Tray::with_backend("en", events, move || {
            Ok((
                move || {
                    let _ = stop.send(());
                },
                move |_session: Session| {
                    pump.recv().unwrap();
                    done.send(()).unwrap();
                },
            ))
        })
        .unwrap();
        if loss {
            interrupt.send(()).unwrap();
            assert_eq!(receiver.blocking_recv(), Some(Event::Unavailable));
        }
        drop(tray);
        assert_eq!(cleanup.try_recv(), Ok(()));
        assert_eq!(receiver.try_recv(), Err(TryRecvError::Disconnected));
    }
}

#[cfg(windows)]
#[test]
fn shell_activation_distinguishes_double_click_keyboard_and_context_menu() {
    use tray::win32::{Gesture, gesture};
    use windows::Win32::UI::WindowsAndMessaging::{
        WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_USER,
    };

    // Version 4 packs signed screen coordinates and the icon ID into the callback.
    let position = (100 << 16) | u16::from_ne_bytes((-200i16).to_ne_bytes()) as usize;
    let callback = |message: u32| gesture(position, (1 << 16) | message as isize);
    assert_eq!(callback(WM_LBUTTONDBLCLK), Some(Gesture::Show));
    assert_eq!(callback(WM_USER + 1), Some(Gesture::Show)); // NIN_KEYSELECT
    assert_eq!(callback(WM_LBUTTONUP), None);
    assert_eq!(callback(WM_CONTEXTMENU), Some(Gesture::Menu(-200, 100)));
    assert_eq!(gesture(position, WM_LBUTTONDBLCLK as isize), None);
}
