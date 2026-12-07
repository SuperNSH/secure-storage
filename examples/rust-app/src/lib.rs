use nsh_base::theme;
use nsh_core::element::desktop::window;
use nsh_core::prelude::*;
use nsh_secure_storage::{
    DeleteOptions, ReadOptions, SecureStorage, SecureStorageOptions, WriteOptions,
};

#[native_module("rust-app/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

#[component]
pub fn App() -> impl IntoElement {
    window()
        .id("main")
        .content(|| screen(SecureStorage::new(SecureStorageOptions::default())))
}

pub fn screen(storage: SecureStorage) -> impl IntoElement {
    let owner = Owner::current();
    let status = signal("ready".to_owned());
    let inflight = stored(None::<Spawned<()>>);

    let on_save = move || {
        status.set("saving".to_owned());
        let task = owner.run(|| {
            spawn(async move {
                match storage
                    .write("token", Some("demo-value"), &WriteOptions::default())
                    .await
                {
                    Ok(()) => status.set("saved".to_owned()),
                    Err(error) => status.set(error.code().to_owned()),
                }
            })
        });
        drop(inflight.replace(Some(task)));
    };

    let on_read = move || {
        status.set("reading".to_owned());
        let task = owner.run(|| {
            spawn(async move {
                match storage.read("token", &ReadOptions::default()).await {
                    Ok(Some(value)) => status.set(format!("read {}", value.as_str())),
                    Ok(None) => status.set("read absent".to_owned()),
                    Err(error) => status.set(error.code().to_owned()),
                }
            })
        });
        drop(inflight.replace(Some(task)));
    };

    let on_delete = move || {
        status.set("deleting".to_owned());
        let task = owner.run(|| {
            spawn(async move {
                match storage.delete("token", &DeleteOptions::default()).await {
                    Ok(()) => status.set("deleted".to_owned()),
                    Err(error) => status.set(error.code().to_owned()),
                }
            })
        });
        drop(inflight.replace(Some(task)));
    };

    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_6()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .child(text("nsh-secure-storage"))
        .child(text(move || status.get()))
        .child(
            view()
                .test_id("save")
                .role(AccessibilityRole::Button)
                .label("Save")
                .on_press(on_save)
                .child(text("Save")),
        )
        .child(
            view()
                .test_id("read")
                .role(AccessibilityRole::Button)
                .label("Read")
                .on_press(on_read)
                .child(text("Read")),
        )
        .child(
            view()
                .test_id("delete")
                .role(AccessibilityRole::Button)
                .label("Delete")
                .on_press(on_delete)
                .child(text("Delete")),
        )
}
