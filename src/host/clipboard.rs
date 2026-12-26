//! Écriture du presse-papiers, uniquement à la demande de l'utilisateur.
use windows::core::Result;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;

pub fn copy(window: HWND, text: &str) -> Result<()> {
    let units = rquicklook::marking::clipboard(text);
    // SAFETY : le bloc a la taille copiée. Windows en devient propriétaire si
    // SetClipboardData réussit ; sinon nous le libérons.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, size_of_val(units.as_slice()))?;
        let target = GlobalLock(block).cast::<u16>();
        if target.is_null() {
            let error = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(block));
            return Err(error);
        }
        target.copy_from_nonoverlapping(units.as_ptr(), units.len());
        let _ = GlobalUnlock(block);
        let result = open(window).and_then(|()| {
            let set = EmptyClipboard()
                .and_then(|()| SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(block.0))));
            let _ = CloseClipboard();
            set.map(|_| ())
        });
        if result.is_err() {
            let _ = GlobalFree(Some(block));
        }
        result
    }
}

/// Un autre programme (historique, bureau à distance) peut le tenir un instant.
unsafe fn open(window: HWND) -> Result<()> {
    for _ in 0..10 {
        if OpenClipboard(Some(window)).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    OpenClipboard(Some(window))
}
