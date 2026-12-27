use std::{sync::mpsc, thread, time::Duration};

use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue},
};

use crate::error::{ErrorKind, SecureStorageError};

const SERVICE: &str = "org.freedesktop.secrets";

pub(super) fn unlock_default(timeout: Duration) -> Result<(), SecureStorageError> {
    let connection =
        Connection::session().map_err(|_| SecureStorageError::new(ErrorKind::NotAvailable))?;
    let service = Proxy::new(
        &connection,
        SERVICE,
        "/org/freedesktop/secrets",
        "org.freedesktop.Secret.Service",
    )
    .map_err(|error| failed(&error))?;
    let collection: OwnedObjectPath = service
        .call("ReadAlias", &("default",))
        .map_err(|error| failed(&error))?;
    if collection.as_str() == "/" {
        return Ok(());
    }
    let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service
        .call("Unlock", &(vec![ObjectPath::from(&collection)],))
        .map_err(|error| failed(&error))?;
    if prompt.as_str() == "/" {
        return Ok(());
    }
    complete(&connection, prompt, timeout)
}

fn complete(
    connection: &Connection,
    path: OwnedObjectPath,
    timeout: Duration,
) -> Result<(), SecureStorageError> {
    let prompt = Proxy::new(
        connection,
        SERVICE,
        ObjectPath::from(path),
        "org.freedesktop.Secret.Prompt",
    )
    .map_err(|error| failed(&error))?;
    let mut completed = prompt
        .receive_signal("Completed")
        .map_err(|error| failed(&error))?;
    let () = prompt
        .call("Prompt", &("",))
        .map_err(|error| failed(&error))?;
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let dismissed = completed
            .next()
            .and_then(|signal| signal.body().deserialize::<(bool, OwnedValue)>().ok())
            .map(|(dismissed, _)| dismissed);
        let _ = send.send(dismissed);
    });
    match receive.recv_timeout(timeout) {
        Ok(Some(false)) => Ok(()),
        Ok(_) => Err(SecureStorageError::new(ErrorKind::Locked)),
        Err(_) => {
            let _: zbus::Result<()> = prompt.call("Dismiss", &());
            Err(SecureStorageError::new(ErrorKind::Locked))
        }
    }
}

fn failed(error: &zbus::Error) -> SecureStorageError {
    let kind = match error {
        zbus::Error::MethodError(name, ..)
            if matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.NameHasNoOwner"
                    | "org.freedesktop.DBus.Error.AccessDenied"
            ) =>
        {
            ErrorKind::NotAvailable
        }
        _ => ErrorKind::Backend,
    };
    SecureStorageError::new(kind)
}
