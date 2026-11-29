use super::*;
use jni::{
    JNIEnv,
    objects::{JObject, JString},
    sys::{jbyteArray, jfloat, jint, jstring},
};
use std::{cell::RefCell, path::PathBuf};

struct RenderDocument {
    path: PathBuf,
    renderer: viewer::PageRenderer,
    geometry: Vec<(ann::Box2, [f64; 6])>,
}

thread_local! {
    static DOCUMENT: RefCell<Option<RenderDocument>> = const { RefCell::new(None) };
}

fn raster(path: &Path, page: usize, scale: f32) -> Result<Vec<u8>> {
    DOCUMENT.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_none_or(|cached| cached.path != path) {
            let bytes = convert::read_bounded(path, MAX_FILE)?;
            let geometry = ann::page_geometry(&bytes)?;
            let renderer = viewer::PageRenderer::new(&bytes)?;
            *slot = Some(RenderDocument {
                path: path.to_owned(),
                renderer,
                geometry,
            });
        }
        let document = slot.as_ref().context("No open PDF")?;
        let [width, height] = page_size(&document.geometry, page)?;
        let scale = scale
            .min((3_800_000. / (width * height)).sqrt())
            .min(4096. / width.max(height));
        let ([width, height], data) = document.renderer.render(page, scale)?;
        let mut output = Vec::with_capacity(8 + data.len());
        output.extend((width as u32).to_le_bytes());
        output.extend((height as u32).to_le_bytes());
        output.extend(data);
        Ok(output)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_gokcol_ashina_RustCore_call(
    mut env: JNIEnv,
    _receiver: JObject,
    request: JString,
) -> jstring {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Value> {
        let request: String = env.get_string(&request)?.into();
        ensure!(request.len() <= 1_500_000, "The request is too large");
        perform(serde_json::from_str(&request)?)
    }));
    let response = match result {
        Ok(Ok(result)) => json!({"result": result}),
        Ok(Err(error)) => json!({"error": format!("{error:#}")}),
        Err(_) => json!({"error": "Could not complete the PDF operation"}),
    };
    env.new_string(response.to_string())
        .map(|value| value.into_raw())
        .unwrap_or_default()
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_gokcol_ashina_RustCore_render(
    mut env: JNIEnv,
    _receiver: JObject,
    file: JString,
    page: jint,
    scale: jfloat,
) -> jbyteArray {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Vec<u8>> {
        let path: String = env.get_string(&file)?.into();
        raster(Path::new(&path), usize::try_from(page)?, scale)
    }));
    match result {
        Ok(Ok(data)) => match env.byte_array_from_slice(&data) {
            Ok(array) => return array.into_raw(),
            Err(error) => {
                let _ = env.throw_new("java/io/IOException", error.to_string());
            }
        },
        Ok(Err(error)) => {
            let _ = env.throw_new("java/io/IOException", format!("{error:#}"));
        }
        Err(_) => {
            let _ = env.throw_new("java/io/IOException", "Could not render this page");
        }
    }
    std::ptr::null_mut()
}
