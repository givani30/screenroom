use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use accesskit_android::{jni as adapter_jni, InjectingAdapter};
use gpui::A11yCallbacks;

struct Activation(Box<dyn Fn() -> Option<TreeUpdate> + Send>);

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        (self.0)()
    }
}

struct Action(Box<dyn Fn(ActionRequest) + Send>);

impl ActionHandler for Action {
    fn do_action(&mut self, request: ActionRequest) {
        (self.0)(request);
    }
}

pub(super) fn attach(callbacks: A11yCallbacks) -> Result<InjectingAdapter, String> {
    super::jni::with_env(|env| {
        let activity = super::jni::activity(env)?;
        let host = env
            .call_method(
                &activity,
                jni::jni_str!("accessibilityHost"),
                jni::jni_sig!("()Landroid/view/View;"),
                &[],
            )
            .and_then(|value| value.l())
            .map_err(|error| {
                let _ = env.exception_clear();
                error.to_string()
            })?;
        if host.is_null() {
            return Err("NativeActivity host view is unavailable".into());
        }

        // AccessKit uses JNI 0.21. Both wrappers borrow the same attached thread
        // and local reference frame. Neither takes ownership of the view.
        let mut adapter_env = unsafe { adapter_jni::JNIEnv::from_raw(env.get_raw().cast()) }
            .map_err(|error| error.to_string())?;
        let adapter_host = unsafe { adapter_jni::objects::JObject::from_raw(host.as_raw().cast()) };
        let delegate = adapter_env
            .call_method(
                &adapter_host,
                "getAccessibilityDelegate",
                "()Landroid/view/View$AccessibilityDelegate;",
                &[],
            )
            .and_then(|value| value.l())
            .map_err(|error| error.to_string())?;
        if !delegate.is_null() {
            return Err("NativeActivity host already has an accessibility delegate".into());
        }

        Ok(InjectingAdapter::new(
            &mut adapter_env,
            &adapter_host,
            Activation(callbacks.activation),
            Action(callbacks.action),
        ))
    })
}
