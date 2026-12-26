//! System jobs run on the blocking worker under the existing operation lease.
use prompthub_core::{
    error::{AppError, ErrorCode},
    services::window::{
        PlatformFeature, capability_unavailable_error, notification_permission_denied,
    },
};

#[cfg(target_os = "macos")]
pub use native::{login_status, notify, reveal, set_login};

// SMAppServiceStatus: only Enabled is an approved, active login item.
fn login_state(status: isize) -> Result<bool, AppError> {
    match status {
        0 => Ok(false),
        1 => Ok(true),
        2 => Err(AppError::unauthorized("Approve PromptHub in Login Items")),
        _ => Err(capability_unavailable_error(PlatformFeature::AutoLaunch)),
    }
}

fn login_error(code: isize) -> AppError {
    match code {
        // kSMErrorAuthorizationFailure and kSMErrorLaunchDeniedByUser.
        4 | 11 => AppError::unauthorized("Login permission denied"),
        // kSMErrorJobNotFound and kSMErrorAlreadyRegistered during a change.
        6 | 12 => AppError::conflict("Login registration changed"),
        _ => capability_unavailable_error(PlatformFeature::AutoLaunch),
    }
}

fn permission(granted: bool, error: Option<ErrorCode>) -> Result<(), AppError> {
    match error {
        Some(ErrorCode::Unauthorized) => Err(notification_permission_denied()),
        Some(_) => Err(capability_unavailable_error(PlatformFeature::Notifications)),
        None if !granted => Err(notification_permission_denied()),
        None => Ok(()),
    }
}

#[cfg(target_os = "macos")]
mod native {
    use std::{
        path::Path,
        sync::{LazyLock, mpsc},
        time::Duration,
    };

    use block2::{DynBlock, RcBlock};
    use objc2::{
        AnyThread, MainThreadMarker, define_class, msg_send,
        rc::{Retained, autoreleasepool},
        runtime::{AnyClass, AnyObject, Bool, ProtocolObject},
    };
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{
        NSBundle, NSError, NSObject, NSObjectProtocol, NSString, NSUUID, ns_string,
    };
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNErrorCode, UNErrorDomain, UNMutableNotificationContent,
        UNNotification, UNNotificationPresentationOptions, UNNotificationRequest,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };
    use prompthub_core::{identity::APPLICATION_ID, services::window::NotificationPayload};

    use super::*;

    fn bundled() -> bool {
        let bundle = NSBundle::mainBundle();
        bundle
            .bundleIdentifier()
            .is_some_and(|id| id.isEqualToString(&NSString::from_str(APPLICATION_ID)))
            && bundle.bundlePath().hasSuffix(ns_string!(".app"))
    }

    pub fn login_status() -> Result<bool, AppError> {
        login(None)
    }

    pub fn set_login(enabled: bool) -> Result<bool, AppError> {
        login(Some(enabled))
    }

    fn login(request: Option<bool>) -> Result<bool, AppError> {
        autoreleasepool(|_| {
            let unavailable = || capability_unavailable_error(PlatformFeature::AutoLaunch);
            if !bundled() {
                return Err(unavailable());
            }
            // SMAppService was introduced in macOS 13. Resolve it at runtime so
            // older versions can still run the app without a login capability.
            let framework = NSBundle::bundleWithPath(ns_string!(
                "/System/Library/Frameworks/ServiceManagement.framework"
            ))
            .ok_or_else(unavailable)?;
            // SAFETY: this absolute path names an Apple system framework only.
            if !unsafe { framework.load() } {
                return Err(unavailable());
            }
            let class = AnyClass::get(c"SMAppService").ok_or_else(unavailable)?;
            // SAFETY: the main app service manages the running bundle only, not
            // another app's LaunchAgent or a path derived from user settings.
            let service: Retained<AnyObject> = unsafe { msg_send![class, mainAppService] };
            let status = || {
                // SAFETY: SMAppService.status is an NSInteger.
                login_state(unsafe { msg_send![&*service, status] })
            };
            let current = status()?;
            if let Some(enabled) = request
                && current != enabled
            {
                // SAFETY: both return BOOL and take a single NSError** out parameter.
                let result: Result<(), Retained<NSError>> = unsafe {
                    if enabled {
                        msg_send![&*service, registerAndReturnError: _]
                    } else {
                        msg_send![&*service, unregisterAndReturnError: _]
                    }
                };
                result.map_err(|error| login_error(error.code()))?;
                return status();
            }
            Ok(current)
        })
    }

    define_class!(
        // SAFETY: this stateless NSObject can receive presentation callbacks
        // on any queue; it never accesses application or window state.
        #[unsafe(super = NSObject)]
        #[name = "PromptHubNotificationPresenter"]
        struct Presenter;

        unsafe impl NSObjectProtocol for Presenter {}

        unsafe impl UNUserNotificationCenterDelegate for Presenter {
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                done.call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
            }
        }
    );

    // The center holds its delegate weakly. Respect a delegate already
    // installed by GPUI; otherwise the foreground test needs its own.
    fn ensure_presenter(center: &UNUserNotificationCenter) {
        static PRESENTER: LazyLock<Retained<Presenter>> = LazyLock::new(|| {
            // SAFETY: NSObject's designated initializer; no instance data.
            unsafe { msg_send![Presenter::alloc(), init] }
        });
        if center.delegate().is_none() {
            center.setDelegate(Some(ProtocolObject::from_ref(&**PRESENTER)));
        }
    }

    fn notification_error(error: &NSError) -> ErrorCode {
        // SAFETY: UNErrorDomain is an immutable constant in UserNotifications.
        if unsafe { UNErrorDomain }.is_some_and(|domain| error.domain().isEqualToString(domain))
            && error.code() == UNErrorCode::NotificationsNotAllowed.0
        {
            ErrorCode::Unauthorized
        } else {
            ErrorCode::CapabilityUnavailable
        }
    }

    pub fn notify(payload: &NotificationPayload) -> Result<(), AppError> {
        autoreleasepool(|_| {
            // UserNotifications aborts an unbundled process. The callbacks may
            // need the main queue, so never wait for them on that queue.
            if !bundled() || MainThreadMarker::new().is_some() {
                return Err(capability_unavailable_error(PlatformFeature::Notifications));
            }
            let center = UNUserNotificationCenter::currentNotificationCenter();
            ensure_presenter(&center);
            let (send, result) = mpsc::channel();
            let prompt = RcBlock::new(move |granted: Bool, error: *mut NSError| {
                // SAFETY: the framework lends the optional NSError for this callback.
                let error = unsafe { error.as_ref() }.map(notification_error);
                let _ = send.send((granted.as_bool(), error));
            });
            center.requestAuthorizationWithOptions_completionHandler(
                UNAuthorizationOptions::Alert,
                &prompt,
            );
            let (granted, error) = result
                .recv_timeout(Duration::from_secs(30))
                .map_err(|_| AppError::timeout("Notification permission timed out"))?;
            permission(granted, error)?;

            let content = UNMutableNotificationContent::new();
            content.setTitle(&NSString::from_str(&payload.title));
            content.setBody(&NSString::from_str(&payload.body));
            let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
                &NSUUID::new().UUIDString(),
                &content,
                None,
            );
            let (send, result) = mpsc::channel();
            let submitted = RcBlock::new(move |error: *mut NSError| {
                // SAFETY: the framework lends the optional NSError for this callback.
                let _ = send.send(unsafe { error.as_ref() }.map(notification_error));
            });
            center.addNotificationRequest_withCompletionHandler(&request, Some(&submitted));
            let error = result
                .recv_timeout(Duration::from_secs(10))
                .map_err(|_| AppError::timeout("Notification submission timed out"))?;
            permission(true, error)
        })
    }

    pub fn reveal(path: &Path) -> Result<(), AppError> {
        autoreleasepool(|_| {
            let unavailable = || AppError::capability_unavailable("Finder is unavailable");
            let location = NSString::from_str(path.to_str().ok_or_else(unavailable)?);
            let workspace = NSWorkspace::sharedWorkspace();
            // NSWorkspace's file-viewer API opens folders and selects files.
            // Never open the database or invoke a package's executable.
            let sent = if path.is_dir() {
                workspace.selectFile_inFileViewerRootedAtPath(None, &location)
            } else {
                workspace.selectFile_inFileViewerRootedAtPath(Some(&location), ns_string!(""))
            };
            if sent { Ok(()) } else { Err(unavailable()) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prompthub_core::error::ErrorCode;

    #[test]
    fn login_requires_actual_approval_not_just_a_successful_registration_call() {
        assert!(!login_state(0).unwrap());
        assert!(login_state(1).unwrap());
        assert_eq!(login_state(2).unwrap_err().code, ErrorCode::Unauthorized);
        for absent in [3, 4] {
            assert_eq!(
                login_state(absent).unwrap_err().code,
                ErrorCode::CapabilityUnavailable
            );
        }
        assert_eq!(login_error(11).code, ErrorCode::Unauthorized);
        assert_eq!(login_error(12).code, ErrorCode::Conflict);
        assert_eq!(login_error(3).code, ErrorCode::CapabilityUnavailable);
    }

    #[test]
    fn notification_permission_and_submission_failures_are_distinct() {
        assert_eq!(
            permission(false, None).unwrap_err().code,
            ErrorCode::Unauthorized
        );
        assert_eq!(
            permission(true, Some(ErrorCode::Unauthorized))
                .unwrap_err()
                .code,
            ErrorCode::Unauthorized
        );
        assert_eq!(
            permission(false, Some(ErrorCode::CapabilityUnavailable))
                .unwrap_err()
                .code,
            ErrorCode::CapabilityUnavailable
        );
    }
}
