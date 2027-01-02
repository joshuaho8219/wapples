//! Windows' own way of handing a file to another app or device.

use super::win::hw;
use windows::core::*;
use windows::ApplicationModel::DataTransfer::*;
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows_collections::IIterable;

pub fn file(owner: isize, path: &str) -> Result<()> {
    let name = crate::logic::files::file_name(path).to_string();
    let path = path.to_string();
    unsafe {
        let all: IDataTransferManagerInterop = windows::core::factory::<DataTransferManager, _>()?;
        let m: DataTransferManager = all.GetForWindow(hw(owner))?;
        // Windows asks what it is once its own window is there.
        m.DataRequested(&TypedEventHandler::new(move |_, e: Ref<DataRequestedEventArgs>| {
            let r = e.ok()?.Request()?;
            let wait = r.GetDeferral()?;
            let d = r.Data()?;
            d.Properties()?.SetTitle(&HSTRING::from(name.as_str()))?;
            let f: IStorageItem = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_str()))?.join()?.cast()?;
            d.SetStorageItemsReadOnly(&IIterable::<IStorageItem>::from(vec![Some(f)]))?;
            wait.Complete()
        }))?;
        all.ShowShareUIForWindow(hw(owner))
    }
}
