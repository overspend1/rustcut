use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub fn cache_dir() -> PathBuf {
    our_dir("LOCALAPPDATA", "Library/Caches", ("XDG_CACHE_HOME", ".cache"))
}

/// Where a system wants a program to keep things: Windows says it in a variable, a Mac has a fixed place in the home
/// folder, Linux has both.
pub fn our_dir(windows: &str, mac: &str, linux: (&str, &str)) -> PathBuf {
    let (told, usual) = if cfg!(windows) {
        (std::env::var_os(windows), linux.1)
    } else if cfg!(target_os = "macos") {
        (None, mac)
    } else {
        (std::env::var_os(linux.0), linux.1)
    };
    let base = told.map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(usual)));
    let dir = base.unwrap_or_else(std::env::temp_dir).join("rustcut");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn cached(dir: &Path) -> Vec<(SystemTime, u64, PathBuf)> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|e| {
            e.path().extension().is_some_and(|x| ["sound", "pcm", "proxy", "steady", "people", "heard", "part"].iter().any(|k| x == *k))
        })
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())))
        .collect()
}

pub fn cache_size() -> u64 {
    cached(&cache_dir()).iter().map(|f| f.1).sum()
}

/// Drop what was not used for longest until the cache is at most `max` bytes. Files that a rustcut window
/// has open are locked and stay, and so do those still being written.
pub fn clean_cache(max: u64) {
    clean(&cache_dir(), max);
}

pub(super) fn clean(dir: &Path, max: u64) {
    // Sounds with 16 bit, from before 0.3.0-beta.7. An older rustcut beside this one still makes and uses them
    let old = |f: &(SystemTime, u64, PathBuf)| f.2.extension().is_some_and(|x| x == "pcm") && f.0.elapsed().unwrap_or_default() > OLD;
    let mut files = cached(dir);
    files.retain(|f| !(old(f) && drop_unused(&f.2)));
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (when, len, path) in files {
        if total <= max {
            break;
        }
        let writing = path.extension().is_some_and(|x| x == "part") && when.elapsed().unwrap_or_default() < Duration::from_secs(600);
        if !writing && drop_unused(&path) {
            total -= len;
        }
    }
}

/// so long after an older rustcut has used one
const OLD: Duration = Duration::from_secs(2 * 86400);

/// Delete a file that no rustcut has open.
fn drop_unused(path: &Path) -> bool {
    let free = std::fs::File::open(path).is_ok_and(|f| f.try_lock().is_ok());
    let gone = free && std::fs::remove_file(path).is_ok();
    if gone {
        let _ = std::fs::remove_file(path.with_extension("gain"));
    }
    gone
}

/// bytes that are free where this folder is, or will be
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = dir.ancestors().find(|d| d.is_dir())?;
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, all: *mut u64, empty: *mut u64) -> i32;
        }
        let name: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(dir.as_os_str()).chain([0]).collect();
        let mut free = 0;
        // SAFETY: the name ends with a zero, and the two numbers that are not wanted may be nowhere
        let ok = unsafe { GetDiskFreeSpaceExW(name.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("df").arg("-Pk").arg(dir).stderr(std::process::Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        // from the back, the name of a disk can have spaces
        let words: Vec<&str> = text.lines().nth(1)?.split_whitespace().collect();
        let used = words.iter().position(|w| w.ends_with('%'))?;
        words.get(used.checked_sub(1)?)?.parse::<u64>().ok().map(|k| k * 1024)
    }
}

#[test]
fn cleaning_leaves_what_is_in_use() {
    let d = crate::media::tests::dir("cache");
    let old = SystemTime::now() - Duration::from_secs(5000);
    for (i, name) in ["a.sound", "b.proxy", "c.sound", "new.part", "old.part", "note.txt"].iter().enumerate() {
        std::fs::write(d.join(name), [0; 100]).unwrap();
        let f = std::fs::File::options().append(true).open(d.join(name)).unwrap();
        f.set_modified(if *name == "new.part" { SystemTime::now() } else { old + Duration::from_secs(i as u64) }).unwrap();
    }
    let left = || {
        let mut n: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        n.join(" ")
    };
    let used = std::fs::File::open(d.join("a.sound")).unwrap();
    used.try_lock_shared().unwrap();
    clean(&d, 400);
    assert_eq!(left(), "a.sound c.sound new.part note.txt old.part");
    clean(&d, 0);
    assert_eq!(left(), "a.sound new.part note.txt");
    // unlock, closing is not enough: another test process holds a copy
    used.unlock().unwrap();
    clean(&d, 0);
    assert_eq!(left(), "new.part note.txt");
    // the 16 bit sounds of older versions: they count, and go once nobody has used them for two days, however much room there is
    for (name, days) in [("used.pcm", 1), ("left.pcm", 3), ("left.gain", 3), ("own.sound", 3)] {
        std::fs::write(d.join(name), [0; 100]).unwrap();
        let f = std::fs::File::options().append(true).open(d.join(name)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(days * 86400)).unwrap();
    }
    assert_eq!(cached(&d).iter().map(|f| f.1).sum::<u64>(), 400);
    clean(&d, 1 << 30);
    assert_eq!(left(), "new.part note.txt own.sound used.pcm");
    clean(&d, 0);
    assert_eq!(left(), "new.part note.txt");
    crate::media::tests::clear(&d);
}
