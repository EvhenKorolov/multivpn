//! Обои рабочего стола для стеклянного оформления: маленькая копия, остальное размывает страница.
//! Вид тот же, что в MultiRDP.
use base64::Engine;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::SystemTime;
use windows::core::{Result, HSTRING};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SIZE: (u32, u32) = (192, 108);
type Made = (PathBuf, Option<SystemTime>, String);
static LAST: Mutex<Option<Made>> = Mutex::new(None);

fn path() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr().cast()), Default::default()) }.ok()?;
    let text = String::from_utf16_lossy(buf.split(|c| *c == 0).next()?);
    Some(PathBuf::from(text)).filter(|p| p.is_file())
}

/// Уменьшенные обои строкой data:. None: вместо картинки сплошной цвет.
#[tauri::command(async)]
pub fn wallpaper() -> Option<String> {
    let path = path()?;
    let time = path.metadata().and_then(|m| m.modified()).ok();
    let mut last = LAST.lock().unwrap();
    if let Some((_, _, url)) = last.as_ref().filter(|(p, t, _)| *p == path && *t == time) {
        return Some(url.clone());
    }
    let rgb = unsafe { shrink(&path) }.ok()?;
    let mut file = vec![];
    let mut png = png::Encoder::new(&mut file, SIZE.0, SIZE.1);
    png.set_color(png::ColorType::Rgb);
    png.write_header().ok()?.write_image_data(&rgb).ok()?;
    let url = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&file));
    *last = Some((path, time, url.clone()));
    Some(url)
}

unsafe fn shrink(path: &std::path::Path) -> Result<Vec<u8>> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let file = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
    let small = wic.CreateBitmapScaler()?;
    small.Initialize(&file.GetFrame(0)?, SIZE.0, SIZE.1, WICBitmapInterpolationModeFant)?;
    let rgb = wic.CreateFormatConverter()?;
    rgb.Initialize(&small, &GUID_WICPixelFormat24bppRGB, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let mut out = vec![0; (SIZE.0 * SIZE.1 * 3) as usize];
    rgb.CopyPixels(std::ptr::null(), SIZE.0 * 3, &mut out)?;
    Ok(out)
}
