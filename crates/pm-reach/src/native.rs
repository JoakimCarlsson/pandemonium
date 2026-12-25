//! What the phone app's Kotlin calls on Android: the functions of its object `Native`.

use std::sync::{Mutex, Once, PoisonError};

use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::jint;

use crate::{Error, Route, Way};

/// The way that is open, with the key and the relay it was opened for.
static OPEN: Mutex<Option<(String, String, Way)>> = Mutex::new(None);

/// Done once the app was made known to the part that reads the phone's DNS servers.
static INTRODUCED: Once = Once::new();

/// Makes the app's `context` known to the part that asks Android for the phone's DNS servers.
fn introduce(env: &mut JNIEnv<'_>, context: &JObject<'_>) {
    let (Ok(machine), Ok(context)) = (env.get_java_vm(), env.new_global_ref(context)) else {
        return;
    };
    // SAFETY: the virtual machine lives as long as the process, and the reference to the context is never let go of.
    unsafe {
        iroh::dns::install_android_jni_context(
            machine.get_java_vm_pointer().cast(),
            context.as_obj().as_raw().cast(),
        );
    }
    std::mem::forget(context);
}

/// The port that leads to the server with `key` at `relay`, opening the way unless it is open.
fn port(key: String, relay: String) -> Result<u16, Error> {
    let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((held, at, way)) = open.as_ref()
        && *held == key
        && *at == relay
    {
        return Ok(way.port());
    }
    *open = None;
    let way = Way::open(&key, &relay)?;
    let port = way.port();
    *open = Some((key, relay, way));
    Ok(port)
}

/// `Native.open`: the port of the phone that leads to the server with `key` at `relay`; throws when there is no way.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_joakimcarlsson_pandemonium_reach_Native_open(
    mut env: JNIEnv<'_>,
    _this: JObject<'_>,
    context: JObject<'_>,
    key: JString<'_>,
    relay: JString<'_>,
) -> jint {
    INTRODUCED.call_once(|| introduce(&mut env, &context));
    let (Ok(key), Ok(relay)) = (
        env.get_string(&key).map(String::from),
        env.get_string(&relay).map(String::from),
    ) else {
        return 0;
    };
    match port(key, relay) {
        Ok(port) => port.into(),
        Err(reason) => {
            let _ = env.throw_new("java/io/IOException", reason.to_string());
            0
        }
    }
}

/// `Native.close`: closes the way that is open, with the connections through it.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_joakimcarlsson_pandemonium_reach_Native_close(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) {
    *OPEN.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// `Native.route`: 1 when what is sent goes straight to the server, 2 when it goes through the relay, 0 when nothing is connected.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_joakimcarlsson_pandemonium_reach_Native_route(
    _env: JNIEnv<'_>,
    _this: JObject<'_>,
) -> jint {
    let open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
    match open.as_ref().and_then(|(_, _, way)| way.route()) {
        Some(Route::Direct) => 1,
        Some(Route::Relayed) => 2,
        None => 0,
    }
}
