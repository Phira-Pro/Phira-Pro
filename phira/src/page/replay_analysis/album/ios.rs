use anyhow::{Context, Result};
use objc2::{define_class, msg_send, rc::Retained, sel, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSError, NSObject, NSObjectProtocol, NSString};
use objc2_ui_kit::UIImage;
use std::{cell::RefCell, path::Path, sync::Mutex};
static RESULT: Mutex<Option<Result<String>>> = Mutex::new(None);
static PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
thread_local! {static DELEGATE:RefCell<Option<Retained<AlbumDelegate>>>=const{RefCell::new(None)};}
define_class! {
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    struct AlbumDelegate;
    unsafe impl NSObjectProtocol for AlbumDelegate {}
    impl AlbumDelegate {
        #[unsafe(method(image:didFinishSavingWithError:contextInfo:))]
        fn saved(&self,_image:&UIImage,error:Option<&NSError>,_context:*mut std::ffi::c_void) {
            PENDING.store(false,std::sync::atomic::Ordering::Relaxed);
            *RESULT.lock().unwrap()=Some(match error{Some(e)=>Err(anyhow::anyhow!("Failed to save to the album: {}",e.localizedDescription())),None=>Ok("Image saved to the album".into())});
        }
    }
}
pub fn start(path: &Path) -> Result<()> {
    let mtm = MainThreadMarker::new().context("Saving to the album must start on the main thread")?;
    anyhow::ensure!(!PENDING.load(std::sync::atomic::Ordering::Relaxed),"The previous image is still saving; try again shortly");
    let image = UIImage::imageWithContentsOfFile(&NSString::from_str(path.to_string_lossy().as_ref())).context("Couldn't read the analysis image")?;
    let delegate: Retained<AlbumDelegate> = unsafe { msg_send![super(AlbumDelegate::alloc(mtm).set_ivars(())), init] };
    *RESULT.lock().unwrap() = None;
    PENDING.store(true,std::sync::atomic::Ordering::Relaxed);
    unsafe {
        image.write_to_saved_photos_album(Some(&delegate), Some(sel!(image:didFinishSavingWithError:contextInfo:)), std::ptr::null_mut());
    }
    DELEGATE.with(|v| *v.borrow_mut() = Some(delegate));
    Ok(())
}
pub fn take() -> Option<Result<String>> {
    RESULT.lock().unwrap().take()
}
