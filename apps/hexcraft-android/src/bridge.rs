//! Calls into `HexcraftActivity` (packaging/android/java): Android's document picker, the images
//! other apps hand to Hexcraft, and reading content:// documents.

use jni::JavaVM;
use jni::objects::{JByteArray, JObject, JObjectArray, JString, JValue};

/// The activity, reached from any thread.
pub struct Activity {
    vm: JavaVM,
    activity: jni::objects::GlobalRef,
}

impl Activity {
    /// The activity of `app`, or `None` if Java can't be reached.
    pub fn of(app: &winit::platform::android::activity::AndroidApp) -> Option<Self> {
        #[allow(unsafe_code)]
        // SAFETY: android-activity hands out the process's JavaVM and the activity object, which
        // stay valid while the app runs; the activity reference is promoted to a global one at once.
        let (vm, local) = unsafe { (JavaVM::from_raw(app.vm_as_ptr().cast()).ok()?, JObject::from_raw(app.activity_as_ptr().cast())) };
        let activity = {
            let env = vm.attach_current_thread().ok()?;
            env.new_global_ref(&local).ok()?
        };
        Some(Self { vm, activity })
    }

    fn call<T>(&self, run: impl FnOnce(&mut jni::JNIEnv<'_>, &JObject<'_>) -> jni::errors::Result<T>) -> Option<T> {
        let mut env = self.vm.attach_current_thread().ok()?;
        let result = run(&mut env, self.activity.as_obj());
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
            return None;
        }
        result.ok()
    }

    fn strings(env: &mut jni::JNIEnv<'_>, array: JObject<'_>) -> jni::errors::Result<Option<Vec<String>>> {
        if array.is_null() {
            return Ok(None);
        }
        let array = JObjectArray::from(array);
        let n = env.get_array_length(&array)?;
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let item = JString::from(env.get_object_array_element(&array, i)?);
            out.push(env.get_string(&item)?.into());
        }
        Ok(Some(out))
    }

    /// Shows the document picker; [`Self::take_picked`] has the answer.
    pub fn pick_documents(&self, multiple: bool) {
        let _ = self.call(|env, a| env.call_method(a, "pickDocuments", "(Z)V", &[JValue::Bool(u8::from(multiple))]).map(|_| ()));
    }

    /// The picked documents once answered (empty when cancelled); `None` while the picker is up.
    pub fn take_picked(&self) -> Option<Vec<String>> {
        self.call(|env, a| {
            let array = env.call_method(a, "takePicked", "()[Ljava/lang/String;", &[])?.l()?;
            Self::strings(env, array)
        })
        .flatten()
    }

    /// Documents other apps sent with Open with, Edit or Share since the last call.
    pub fn take_incoming(&self) -> Vec<String> {
        self.call(|env, a| {
            let array = env.call_method(a, "takeIncoming", "()[Ljava/lang/String;", &[])?.l()?;
            Self::strings(env, array)
        })
        .flatten()
        .unwrap_or_default()
    }

    /// The document's bytes and the name to show it under.
    pub fn read(&self, uri: &str) -> Option<(String, Vec<u8>)> {
        self.call(|env, a| {
            let juri = env.new_string(uri)?;
            let bytes = env.call_method(a, "readUri", "(Ljava/lang/String;)[B", &[JValue::Object(&juri)])?.l()?;
            if bytes.is_null() {
                return Ok(None);
            }
            let bytes = env.convert_byte_array(JByteArray::from(bytes))?;
            let name = env.call_method(a, "displayName", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&juri)])?.l()?;
            let name: String = env.get_string(&JString::from(name))?.into();
            let mime = env.call_method(a, "mimeType", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&juri)])?.l()?;
            let mime: Option<String> = if mime.is_null() { None } else { Some(env.get_string(&JString::from(mime))?.into()) };
            Ok(Some((with_extension(name, mime.as_deref()), bytes)))
        })
        .flatten()
    }
}

/// `name` with an extension the importer recognises, taken from `mime` when the name has none
/// (a gallery often names a photo `1000012345`).
fn with_extension(name: String, mime: Option<&str>) -> String {
    if std::path::Path::new(&name).extension().is_some() {
        return name;
    }
    let ext = match mime {
        Some("image/jpeg") => "jpg",
        Some("image/png") => "png",
        Some("image/webp") => "webp",
        Some("image/gif") => "gif",
        Some("image/heic" | "image/heif") => "heic",
        Some("image/tiff") => "tif",
        Some("image/bmp") => "bmp",
        Some("image/avif") => "avif",
        Some("image/vnd.adobe.photoshop" | "application/x-photoshop" | "application/photoshop" | "application/psd") => "psd",
        _ => return name,
    };
    format!("{name}.{ext}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_without_an_extension_takes_the_types() {
        assert_eq!(super::with_extension("1000012345".into(), Some("image/jpeg")), "1000012345.jpg");
        assert_eq!(super::with_extension("art.psd".into(), Some("image/png")), "art.psd");
        assert_eq!(super::with_extension("odd".into(), None), "odd");
    }
}
