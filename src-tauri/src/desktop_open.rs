use std::{collections::VecDeque, ffi::OsString, path::PathBuf, sync::Mutex};

#[derive(Default)]
pub struct DesktopOpenQueue(Mutex<VecDeque<String>>);

impl DesktopOpenQueue {
    pub fn enqueue(&self, paths: impl IntoIterator<Item = PathBuf>) -> bool {
        let mut queue = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for path in paths {
            if !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            {
                continue;
            }
            let path = if path.is_absolute() {
                path
            } else if let Ok(cwd) = std::env::current_dir() {
                cwd.join(path)
            } else {
                continue;
            };
            let Some(path) = path.to_str() else {
                log::warn!("Cannot open a path that is not valid Unicode");
                continue;
            };
            if !queue.iter().any(|existing| existing == path) {
                queue.push_back(path.to_owned());
                changed = true;
            }
        }
        changed
    }

    pub fn drain(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }
}

pub fn positional_paths(args: impl IntoIterator<Item = OsString>) -> Vec<PathBuf> {
    args.into_iter()
        .skip(1)
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
        .map(PathBuf::from)
        .collect()
}

#[cfg(target_os = "macos")]
pub fn file_urls(urls: impl IntoIterator<Item = tauri::Url>) -> Vec<PathBuf> {
    urls.into_iter()
        .filter_map(|url| url.to_file_path().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_filters_extensions_and_deduplicates_pending_paths() {
        let q = DesktopOpenQueue::default();
        let a = std::env::temp_dir().join("a.PDF");
        let b = std::env::temp_dir().join("b.pdf");
        assert!(q.enqueue([
            a.clone(),
            a.clone(),
            std::env::temp_dir().join("no.txt"),
            b.clone()
        ]));
        assert_eq!(q.drain(), vec![a.to_string_lossy(), b.to_string_lossy()]);
        assert!(q.enqueue([a.clone()]));
        assert_eq!(q.drain(), vec![a.to_string_lossy()]);
        assert!(q.drain().is_empty());
    }

    #[test]
    fn arguments_ignore_program_and_flags() {
        let args = ["app", "-psn_0_1", "a.pdf", "b.PDF"].map(OsString::from);
        assert_eq!(
            positional_paths(args),
            vec![PathBuf::from("a.pdf"), PathBuf::from("b.PDF")]
        );
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn accepts_file_urls_and_decodes_escaped_paths() {
        let urls = ["file:///tmp/a%20b.pdf", "https://example.com/c.pdf"]
            .map(|url| tauri::Url::parse(url).unwrap());
        assert_eq!(file_urls(urls), vec![PathBuf::from("/tmp/a b.pdf")]);
    }
}
