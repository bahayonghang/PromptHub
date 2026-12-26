//! AppKit owns the run loop. Never create, mutate or release a status item
//! on the startup worker, or terminate the application from a menu action.
use std::{cell::RefCell, ffi::c_void, ptr::null_mut};

use dispatch2::MainThreadBound;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::AnyObject, sel,
};
use objc2_app_kit::{NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
use objc2_foundation::{NSObject, NSString, ns_string};

use super::{AppError, Session, unavailable};

define_class!(
    // SAFETY: NSObject has no extra subclassing requirements. All calls
    // originate from the status item or its menu on the main thread.
    #[unsafe(super = NSObject)]
    #[name = "PromptHubStatusMenuTarget"]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<Session>>]
    struct Target;

    impl Target {
        #[unsafe(method(selectPromptHubAction:))]
        fn select(&self, item: &NSMenuItem) {
            if let Some(session) = self.ivars().borrow().as_ref() {
                session.select(item.tag() as i32);
            }
        }

        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe(
            &self,
            _key: &NSString,
            item: &NSStatusItem,
            _change: &AnyObject,
            _context: *mut c_void,
        ) {
            // Losing the restore route while hidden must bring the content
            // window back. Dropping the live session reports this exactly once.
            if !item.isVisible() {
                self.ivars().take();
            }
        }
    }
);

pub(super) struct Status {
    item: Retained<NSStatusItem>,
    target: Retained<Target>,
    actions: [Retained<NSMenuItem>; 2],
}

impl Status {
    pub(super) fn install(
        session: impl FnOnce() -> Session,
    ) -> Result<MainThreadBound<Self>, AppError> {
        let mtm = MainThreadMarker::new().ok_or_else(unavailable)?;
        let bar = NSStatusBar::systemStatusBar();
        let item = bar.statusItemWithLength(NSVariableStatusItemLength);
        let Some(button) = item.button(mtm).filter(|_| item.isVisible()) else {
            bar.removeStatusItem(&item);
            return Err(unavailable());
        };
        button.setTitle(ns_string!("PromptHub"));
        let session = session();
        let entries = session.menu();
        let target = Target::alloc(mtm).set_ivars(RefCell::new(Some(session)));
        // SAFETY: NSObject's designated initializer. Status retains the target
        // for both the weak menu actions and the lifetime of the KVO subscription.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        let menu = NSMenu::new(mtm);
        let actions = entries.map(|(id, label)| {
            let action = NSMenuItem::new(mtm);
            action.setTitle(&NSString::from_str(label));
            action.setTag(id as isize);
            // SAFETY: Target handles selectPromptHubAction: with the sending NSMenuItem.
            unsafe {
                action.setTarget(Some(&target));
                action.setAction(Some(sel!(selectPromptHubAction:)));
            }
            menu.addItem(&action);
            action
        });
        item.setMenu(Some(&menu));
        // SAFETY: visible is the status item's observable property. Only this
        // item can message the private target and Drop removes it before teardown.
        let () = unsafe {
            msg_send![&*item, addObserver: &*target, forKeyPath: ns_string!("visible"),
                      options: 0usize, context: null_mut::<c_void>()]
        };
        Ok(MainThreadBound::new(
            Self {
                item,
                target,
                actions,
            },
            mtm,
        ))
    }

    pub(super) fn refresh(&self) {
        let Some(entries) = self.target.ivars().borrow().as_ref().map(Session::menu) else {
            return;
        };
        for (action, (_, label)) in self.actions.iter().zip(entries) {
            action.setTitle(&NSString::from_str(label));
        }
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        // SAFETY: balances the single registration on the same main thread.
        let () = unsafe {
            msg_send![&*self.item, removeObserver: &*self.target, forKeyPath: ns_string!("visible")]
        };
        self.item.setMenu(None);
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}
