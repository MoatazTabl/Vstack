//! What the service does with passwords, keys and codes, and with a history that it can't read.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::{env, fs, process, thread};

use vstack_service::{Error, Service};

const TEXT: &str = "text/plain;charset=utf-8";

fn folder(name: &str) -> PathBuf {
    let folder = env::temp_dir().join(format!("vstack-{name}-{}", process::id()));
    let _ = fs::remove_dir_all(&folder);
    folder
}

fn copy(service: &Service, id: &str, text: &str) {
    service.add(id.into(), text.into(), false, vec![(TEXT.into(), text.into())]).unwrap();
}

/// Its threads may still finish something after the last one lets go of it.
fn stop(service: Arc<Service>) {
    let left = Arc::downgrade(&service);
    drop(service);
    while left.strong_count() > 0 {
        thread::sleep(Duration::from_millis(1));
    }
}

fn hidden(service: &Service) -> (Vec<String>, Vec<String>) {
    let (mut certain, guessed) = service.secrets().unwrap();
    certain.sort();
    (certain, guessed)
}

#[test]
fn only_what_holds_a_key_is_deleted() {
    let folder = folder("holds");
    let service = Service::start(&folder, |_| {}).unwrap();
    let key = ["gh", "p_16C7e42F292c6912E7710c838347Ae178B4a"].concat();
    copy(&service, "key", &format!("Authorization: Bearer {key}"));
    copy(&service, "login", "postgres://user:pass@host/db");
    copy(&service, "text", &format!("Use this header:\nAuthorization: Bearer {key}"));
    copy(&service, "code", "123456");
    assert_eq!(hidden(&service), (vec!["key".into()], vec!["login".into()]));
    // The user knows best, also about the next copy of the same.
    service.set_secret("key", false).unwrap();
    service.set_secret("login", false).unwrap();
    copy(&service, "key2", &format!("Authorization: Bearer {key}"));
    copy(&service, "login2", "postgres://user:pass@host/db");
    assert_eq!(hidden(&service), (vec![], vec![]));
    drop(service);
    let _ = fs::remove_dir_all(folder);
}

#[test]
fn nothing_secret_is_left_after_it_is_closed() {
    let folder = folder("closed");
    let service = Service::start(&folder, |_| {}).unwrap();
    let key = ["gh", "p_16C7e42F292c6912E7710c838347Ae178B4a"].concat();
    copy(&service, "key", &key);
    copy(&service, "kept", &format!("Authorization: Bearer {key}"));
    copy(&service, "text", "hello");
    copy(&service, "removed", "was removed just now");
    service.set_pinned("kept", true).unwrap();
    service.remove("removed").unwrap();
    service.close().unwrap();
    let mut left: Vec<String> = service.recent(0, 9).unwrap().into_iter().map(|item| item.id).collect();
    left.sort();
    assert_eq!(left, ["kept", "text"], "what is pinned stays");
    service.restore("removed").unwrap();
    assert_eq!(service.recent(0, 9).unwrap().len(), 2, "there is nothing left to restore");
    stop(service);
    let _ = fs::remove_dir_all(folder);
}

#[test]
fn codes_are_only_hidden_if_the_user_wants_that() {
    let folder = folder("codes");
    let service = Service::start(&folder, |_| {}).unwrap();
    assert!(!service.hide_codes());
    copy(&service, "before", "111111");
    service.set_hide_codes(true).unwrap();
    copy(&service, "code", "222222");
    copy(&service, "number", "22222");
    assert_eq!(hidden(&service), (vec!["code".into()], vec![]));
    service.set_hide_secrets(false).unwrap();
    copy(&service, "other", "333333");
    copy(&service, "guess", "Summer2024!");
    assert_eq!(hidden(&service), (vec!["code".into(), "other".into()], vec![]), "each has its own setting");
    drop(service);
    let service = Service::start(&folder, |_| {}).unwrap();
    assert!(service.hide_codes(), "it is remembered");
    service.set_hide_codes(false).unwrap();
    assert_eq!(hidden(&service), (vec![], vec![]));
    drop(service);
    let _ = fs::remove_dir_all(folder);
}

#[test]
fn a_newer_history_is_refused_but_not_replaced() {
    let folder = folder("later");
    let service = Service::start(&folder, |_| {}).unwrap();
    copy(&service, "a", "kept");
    stop(service);
    let path = folder.join("history.db");
    // SQLite keeps the version there, and a file of its own would be a dependency.
    let mut bytes = fs::read(&path).unwrap();
    let version: [u8; 4] = bytes[60..64].try_into().unwrap();
    bytes[60..64].copy_from_slice(&(u32::from_be_bytes(version) + 1).to_be_bytes());
    fs::write(&path, &bytes).unwrap();
    let files = || fs::read_dir(&folder).unwrap().map(|file| file.unwrap().file_name()).collect::<Vec<_>>();
    let before = files();

    let service = Service::start(&folder, |event| panic!("{event:?}")).unwrap();
    for _ in 0..3 {
        assert!(matches!(service.recent(0, 10), Err(Error::Newer)));
        let added = service.add("b".into(), "new".into(), false, vec![(TEXT.into(), b"new".to_vec())]);
        assert!(matches!(added, Err(Error::Newer)));
        assert!(matches!(service.clear(), Err(Error::Newer)));
    }
    assert_eq!(service.damaged_file(), "");
    stop(service);
    assert!(fs::read(&path).unwrap() == bytes, "not one byte is different");
    assert_eq!(files(), before, "nothing new is started");

    bytes[60..64].copy_from_slice(&version);
    fs::write(&path, &bytes).unwrap();
    let service = Service::start(&folder, |_| {}).unwrap();
    assert_eq!(service.recent(0, 10).unwrap()[0].text, "kept");
    stop(service);
    let _ = fs::remove_dir_all(folder);
}
