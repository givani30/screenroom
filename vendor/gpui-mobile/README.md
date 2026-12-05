# GPUI Mobile snapshot

Source is GPUI Mobile revision `5f6afdb570ac2d14f239c8b1e81e483392e9afdd`, used under its Apache-2.0 option. The Android window implements GPUI accessibility callbacks using AccessKit's injecting Android adapter. The launcher supplies the NativeActivity content view through `accessibilityHost()`. The JNI wrappers borrow the same attached thread and local reference frame.

[Upstream GPUI Mobile source](https://github.com/itsbalamurali/gpui-mobile/tree/5f6afdb570ac2d14f239c8b1e81e483392e9afdd) · [AccessKit Android adapter](https://docs.rs/accesskit_android/0.7.5/accesskit_android/)
