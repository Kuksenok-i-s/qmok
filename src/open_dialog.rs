//! Нативный диалог «открыть»: аудиофайл или папка (на macOS — одно окно).

use std::path::PathBuf;

/// Файл или папка с аудио; `None` — отмена.
pub fn pick_audio_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        macos::pick_file_or_folder()
    }

    #[cfg(not(target_os = "macos"))]
    {
        rfd::FileDialog::new()
            .set_title("Open audio file")
            .add_filter("Audio", AUDIO_EXTENSIONS)
            .add_filter("All files", &["*"])
            .pick_file()
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::PathBuf;

    use objc2::rc::{autoreleasepool, Retained};
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::{NSArray, NSString};

    use crate::playlist::AUDIO_EXTENSIONS;

    pub fn pick_file_or_folder() -> Option<PathBuf> {
        autoreleasepool(|_| {
            let mtm = MainThreadMarker::new()?;
            let panel = NSOpenPanel::openPanel(mtm);

            let ext_strings: Vec<Retained<NSString>> = AUDIO_EXTENSIONS
                .iter()
                .map(|ext| NSString::from_str(ext))
                .collect();
            let array = NSArray::from_retained_slice(&ext_strings);

            #[allow(deprecated)]
            panel.setAllowedFileTypes(Some(&array));
            panel.setCanChooseFiles(true);
            panel.setCanChooseDirectories(true);
            panel.setAllowsMultipleSelection(false);
            panel.setMessage(Some(&NSString::from_str(
                "Open audio file or folder",
            )));

            let response = panel.runModal();
            if response != NSModalResponseOK {
                return None;
            }

            panel
                .URL()?
                .path()
                .map(|path| PathBuf::from(path.to_string()))
        })
    }
}
