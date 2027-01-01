//! What `Store` keeps (`micro_hosted::store`): a file for each key and for each
//! file of the program, under a folder of the app, and the assets beside the
//! program.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use micro_hosted::store::{Op, Ops};

// The refusals of `Ops`.
const NOT_THERE: i32 = -1;
const TOO_BIG: i32 = -2;
const FAILED: i32 = -3;

/// How many bytes of a name go in one of a disk, which takes 255 letters.
const PART: usize = 120;

pub struct Kept {
    pub folder: PathBuf,
    pub assets: PathBuf,
}

impl Kept {
    fn answer(&self, op: Op, name: &str, value: &[u8], out: &mut [u8]) -> io::Result<i32> {
        match op {
            Op::KvGet => read(&self.key(name), out),
            Op::ReadFile => read(&self.file(name), out),
            Op::ReadAsset => read(&self.assets.join(name), out),
            Op::KvSet => Ok(self.write(&self.key(name), value).unwrap_or(FAILED)),
            Op::WriteFile => Ok(self.write(&self.file(name), value).unwrap_or(FAILED)),
            Op::KvDelete => {
                let key = self.key(name);
                fs::remove_file(&key)?;
                sync_folder(&key);
                Ok(0)
            }
        }
    }

    fn key(&self, name: &str) -> PathBuf {
        under(self.folder.join("keys"), name)
    }

    /// Its folders are folders here too, so as on Android there is no `a/b` where
    /// `a` is a file.
    fn file(&self, name: &str) -> PathBuf {
        name.split('/').fold(self.folder.join("files"), under)
    }

    /// The value takes the place of the old one whole. What a write that was cut
    /// left is under the name that the next one uses.
    fn write(&self, file: &Path, value: &[u8]) -> io::Result<i32> {
        let new = self.folder.join("new");
        fs::create_dir_all(file.parent().unwrap_or(file))?;
        let written = File::create(&new)
            .and_then(|mut file| {
                file.write_all(value)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&new, file));
        if written.is_err() {
            // It may hold the last room of the disk.
            let _ = fs::remove_file(&new);
        }
        written?;
        sync_folder(file);
        Ok(0)
    }
}

impl Ops for Kept {
    fn call(&self, op: Op, name: &str, value: &[u8], out: &mut [u8]) -> i32 {
        self.answer(op, name, value, out).unwrap_or_else(refusal)
    }
}

/// The name in numbers, as some disks take two names for one that differ in case
/// or in the form of an accent. A long one goes on in the folder of its start,
/// whose `-` no other name has.
fn under(folder: PathBuf, name: &str) -> PathBuf {
    let mut parts = name.as_bytes().chunks(PART).peekable();
    let mut path = folder;
    while let Some(part) = parts.next() {
        let mut numbers: String = part.iter().map(|byte| format!("{byte:02x}")).collect();
        if parts.peek().is_some() {
            numbers.push('-');
        }
        path.push(numbers);
    }
    path
}

fn read(file: &Path, out: &mut [u8]) -> io::Result<i32> {
    let mut file = File::open(file)?;
    let about = file.metadata()?;
    if about.is_dir() {
        return Ok(NOT_THERE);
    }
    let length = usize::try_from(about.len()).unwrap_or(usize::MAX);
    let Some(out) = out.get_mut(..length) else {
        return Ok(TOO_BIG);
    };
    file.read_exact(out)?;
    Ok(length as i32)
}

/// Some disks cannot, and what was done stays done.
fn sync_folder(file: &Path) {
    let _ = file.parent().map(|folder| File::open(folder)?.sync_all());
}

/// Where nothing is written, a file that is not there or a path through one is no
/// failure.
pub fn refusal(error: io::Error) -> i32 {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => NOT_THERE,
        _ => FAILED,
    }
}

#[cfg(test)]
pub mod tests {
    use std::ops::Deref;
    use std::os::unix::fs::symlink;

    use micro_hosted::store::{self, BAD_KEY, BAD_PATH, MAX_FILE, MAX_VALUE, NUL_VALUE, Store};
    use micro_ports::{HostCall, HostNode, HostValue};

    use super::*;

    /// A folder for one test, which goes at its end.
    pub struct Temporary(Kept);

    impl Deref for Temporary {
        type Target = Kept;

        fn deref(&self) -> &Kept {
            &self.0
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    pub fn kept(test: &str) -> Temporary {
        let name = format!("micro-ios-store-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        Temporary(Kept {
            folder,
            assets: "../../../fixtures/ios/assets".into(),
        })
    }

    /// A call from a program: what it gives, or "none", or its error.
    fn call(kept: &Kept, key: &str, name: &str, value: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let text = |text: &[u8]| HostValue::String(String::from_utf8(text.to_vec()).unwrap());
        let value = value.map(|value| match key {
            "Store.write_bytes" => HostValue::Bytes(value.to_vec()),
            _ => text(value),
        });
        let args = [Some(text(name.as_bytes())), value];
        let answer = Store::new(kept).with_functions(|registry| {
            let mut all = registry.functions().iter();
            let function = all.find(|function| function.key == key).unwrap();
            (function.call)(args.into_iter().flatten().collect())
        });
        match answer? {
            HostCall::Done(HostValue::Void) => Ok(b"done".to_vec()),
            HostCall::Done(HostValue::Bytes(bytes)) => Ok(bytes),
            HostCall::Done(HostValue::String(text)) => Ok(text.into_bytes()),
            HostCall::Done(HostValue::Compound(tree)) => match tree.nodes() {
                [_, HostNode::Scalar(HostValue::String(text))] => Ok(text.clone().into_bytes()),
                nodes => {
                    assert_eq!(nodes, [HostNode::Optional(false)]);
                    Ok(b"none".to_vec())
                }
            },
            other => panic!("{other:?}"),
        }
    }

    fn done() -> Result<Vec<u8>, String> {
        Ok(b"done".to_vec())
    }

    const FAILURE: &str = "the store could not do that";

    /// Each of these names is another one, in each of the two spaces, and all of
    /// them are there together.
    #[test]
    fn what_is_written_is_read_again_under_its_own_name() {
        let kept = kept("names");
        let [long, longer] = ["x".repeat(256), format!("{}y", "x".repeat(255))];
        let parts = format!("{}/z", "é".repeat(127));
        // As long as the first part of a long name, and as what it is there.
        let [start, numbers] = ["x".repeat(PART), "78".repeat(PART)];
        let names = [
            "a",
            "A",
            "é",
            "e\u{301}",
            "É",
            "61",
            "-",
            " ",
            "новое",
            "😀",
        ];
        let keys = ["..", "/", "a/b", "a\\b", "\n", &long, &longer];
        let files = ["dir/a", "Dir/a", "dir/b", "...", "new", &parts];
        let all = |own: &[&str]| -> Vec<String> {
            let both = [&start, &numbers].map(|name| name.chars().take(250).collect());
            let own = names.iter().chain(own).map(|name| name.to_string());
            both.into_iter().chain(own).collect()
        };
        let spaces = [
            ("Store.set", "Store.get", all(&keys)),
            ("Store.write_bytes", "Store.read_bytes", all(&files)),
        ];
        let value = |space: &str, name: &str| format!("{space} {name}").into_bytes();
        for (write, _, names) in &spaces {
            for name in names {
                let written = call(&kept, write, name, Some(&value(write, name)));
                assert_eq!(written, done(), "{write} {name}");
            }
        }
        for (write, read, names) in &spaces {
            for name in names {
                let found = call(&kept, read, name, None);
                assert_eq!(found, Ok(value(write, name)), "{read} {name}");
            }
        }
        for gone in ["a", "a", &long] {
            assert_eq!(call(&kept, "Store.delete", gone, None), done());
            assert_eq!(call(&kept, "Store.get", gone, None), Ok(b"none".to_vec()));
        }
        let (write, read, _) = spaces[1];
        assert_eq!(call(&kept, read, "a", None), Ok(value(write, "a")));
        assert_eq!(
            call(&kept, "Store.get", "A", None),
            Ok(value("Store.set", "A"))
        );
    }

    #[test]
    fn a_value_is_empty_or_as_long_as_it_may_be() {
        let kept = kept("lengths");
        for (write, read, most) in [
            ("Store.set", "Store.get", MAX_VALUE),
            ("Store.write_text", "Store.read_text", MAX_FILE),
            ("Store.write_bytes", "Store.read_bytes", MAX_FILE),
        ] {
            for length in [most, 0] {
                let value = vec![b'v'; length];
                assert_eq!(call(&kept, write, "a", Some(&value)), done());
                assert_eq!(call(&kept, read, "a", None), Ok(value));
            }
            let over = call(&kept, write, "a", Some(&vec![b'v'; most + 1]));
            assert_eq!(over, Err(store::TOO_BIG.into()));
            assert_eq!(call(&kept, read, "a", None), Ok(vec![]));
        }
        // No write leaves one that is longer.
        fs::write(kept.file("a"), vec![0; MAX_FILE + 1]).unwrap();
        let over = call(&kept, "Store.read_bytes", "a", None);
        assert_eq!(over, Err(store::TOO_BIG.into()));
    }

    #[test]
    fn a_name_that_is_refused_writes_nothing() {
        let kept = kept("refused");
        let long = "x".repeat(257);
        for (name, error) in [
            ("", BAD_KEY),
            (&long, BAD_KEY),
            ("a\0b", BAD_KEY),
            ("../a", BAD_PATH),
            ("a/../b", BAD_PATH),
            ("/a", BAD_PATH),
            ("a\\b", BAD_PATH),
        ] {
            let refused = call(&kept, "Store.write_text", name, Some(b"v"));
            assert_eq!(refused, Err(error.into()), "{name}");
            if error == BAD_KEY {
                let refused = call(&kept, "Store.set", name, Some(b"v"));
                assert_eq!(refused, Err(error.into()), "{name}");
            }
        }
        let refused = call(&kept, "Store.set", "a", Some(b"v\0"));
        assert_eq!(refused, Err(NUL_VALUE.into()));
        assert_eq!(fs::read_dir(&kept.folder).unwrap().count(), 0);
    }

    #[test]
    fn a_file_is_no_folder_and_a_folder_is_no_file() {
        let kept = kept("folders");
        let write = |name| call(&kept, "Store.write_text", name, Some(name.as_bytes()));
        let read = |name| call(&kept, "Store.read_text", name, None);
        for name in ["a", "b/c"] {
            assert_eq!(write(name), done());
        }
        let long = format!("a/{}", "x".repeat(200));
        for name in ["a/b", "a/b/c", &long, "b"] {
            assert_eq!(write(name), Err(FAILURE.into()), "{name}");
            assert_eq!(read(name), Err(store::NOT_THERE.into()), "{name}");
        }
        for name in ["a", "b/c"] {
            assert_eq!(read(name), Ok(name.into()));
        }
    }

    #[test]
    fn an_asset_is_read_from_its_own_folder() {
        let kept = kept("assets");
        let png = fs::read(kept.assets.join("palette.png")).unwrap();
        let asset = |name| call(&kept, "Store.asset", name, None);
        assert_eq!(asset("palette.png"), Ok(png));
        assert_eq!(call(&kept, "Store.write_text", "own", Some(b"v")), done());
        for name in ["own", "deeper", "palette.png/a"] {
            assert_eq!(asset(name), Err(store::NOT_THERE.into()), "{name}");
        }
    }

    /// The disk is full, or the new file cannot be made: the old value stays.
    #[test]
    fn a_write_that_fails_leaves_the_old_value() {
        let kept = kept("full");
        let set = |value| call(&kept, "Store.set", "a", Some(value));
        let old = || call(&kept, "Store.get", "a", None);
        assert_eq!(set(b"old"), done());
        let new = kept.folder.join("new");
        if cfg!(target_os = "linux") {
            symlink("/dev/full", &new).unwrap();
            assert_eq!(set(b"value"), Err(FAILURE.into()));
            assert!(fs::symlink_metadata(&new).is_err());
        }
        // For any user, also one that may write everywhere.
        fs::create_dir(&new).unwrap();
        assert_eq!(set(b"value"), Err(FAILURE.into()));
        assert_eq!(old(), Ok(b"old".to_vec()));
    }

    #[test]
    fn a_write_goes_on_after_one_that_was_cut_and_in_a_folder_that_is_gone() {
        let kept = kept("cut");
        let set = |value| call(&kept, "Store.set", "a", Some(value));
        let get = || call(&kept, "Store.get", "a", None);
        assert_eq!(set(b"old"), done());
        fs::write(kept.folder.join("new"), b"half of something longer").unwrap();
        assert_eq!(get(), Ok(b"old".to_vec()));
        assert_eq!(set(b"value"), done());
        assert_eq!(get(), Ok(b"value".to_vec()));
        assert!(!kept.folder.join("new").exists());
        fs::remove_dir_all(&kept.folder).unwrap();
        assert_eq!(get(), Ok(b"none".to_vec()));
        assert_eq!(call(&kept, "Store.delete", "a", None), done());
        assert_eq!(set(b"again"), done());
        assert_eq!(get(), Ok(b"again".to_vec()));
    }
}
