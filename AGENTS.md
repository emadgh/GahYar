# GahYar project guide

- GahYar is a native Persian calendar for Windows, written in Rust with the Win32 APIs. Preserve right-to-left text and use the bundled Vazirmatn font and the shared palette for UI changes.
- Calendar conversion lives in `src/calendar.rs`. Official occasions live in `src/events.rs`. Keep personal events local and preserve existing records in `%LOCALAPPDATA%/GahYar/personal-events.json` when changing their format.
- The tray, main popup and date refresh are in `src/main.rs`. Event editor and manager windows are in `src/event_window.rs`. Notification delivery and timed reminders are in `src/notifications.rs`, and the in-app card is in `src/event_toast.rs`. Share popup animations through `src/popup_motion.rs`.
- Use the existing Win32 message loop for timers, rendering and owned windows. Release GDI objects and stop timers with the window that owns them.
- Validate on Windows with the MSVC toolchain and Windows SDK. Run `cargo fmt --all -- --check` and `cargo test --target x86_64-pc-windows-msvc`. For popup or event-window changes, run `cargo test --target x86_64-pc-windows-msvc native_event_windows_open_and_size_to_content -- --ignored --test-threads=1` on a Windows desktop.
- Build local test executables with `cargo build --release --target x86_64-pc-windows-msvc`. Use a separate target directory if the existing executable is running. GahYar is single instance, so exit the active copy from the tray before launching another build.
- Keep GitHub pushes and releases for requests that explicitly authorize them.
