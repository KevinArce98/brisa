use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::Pin;

use winit::event_loop::EventLoopProxy;
use zbus::export::futures_core::Stream;
use zbus::message::Type;
use zbus::{Connection, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant, Variant};

use crate::terminal::UserEvent;

const DESTINATION: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.GlobalShortcuts";
const SHORTCUT: &str = "quick-terminal";
const APP_ID: &str = "brisa";

type Shortcuts = Vec<(String, HashMap<String, OwnedVariant>)>;

#[derive(Debug)]
pub enum PortalEvent {
    Bound(Option<String>),
    Unavailable,
    Activated(Option<String>),
}

pub fn start(proxy: EventLoopProxy<UserEvent>, preferred: Option<String>, description: String) {
    std::thread::spawn(move || {
        let send = |event: PortalEvent| proxy.send_event(UserEvent::Portal(event)).is_ok();
        if let Err(error) = pollster::block_on(run(&send, preferred, description)) {
            eprintln!("brisa: the global shortcuts portal is not available: {error}");
            send(PortalEvent::Unavailable);
        }
    });
}

async fn run(send: &impl Fn(PortalEvent) -> bool, preferred: Option<String>, description: String) -> zbus::Result<()> {
    let connection = Connection::session().await?;
    let registry = (APP_ID, HashMap::<&str, Variant>::new());
    let _ = connection.call_method(Some(DESTINATION), PATH, Some("org.freedesktop.host.portal.Registry"), "Register", &registry).await;
    connection.call_method(Some(DESTINATION), PATH, Some("org.freedesktop.DBus.Properties"), "Get", &(INTERFACE, "version")).await?;
    let sender = connection.unique_name().map(|name| name.as_str().trim_start_matches(':').replace('.', "_")).unwrap_or_default();

    let options =
        HashMap::from([("handle_token", Variant::from("brisa_create")), ("session_handle_token", Variant::from("brisa_session"))]);
    let created = request(&connection, &sender, "brisa_create", "CreateSession", &(options,)).await?;
    let session = session_handle(&created).ok_or_else(|| zbus::Error::Failure("CreateSession returned no session".to_string()))?;

    let rule = MatchRule::builder().msg_type(Type::Signal).interface(INTERFACE).path(PATH).build()?;
    let mut signals = MessageStream::for_match_rule(rule, &connection, None).await?;

    let mut shortcut = HashMap::from([("description", Variant::from(description.as_str()))]);
    if let Some(trigger) = preferred.as_deref() {
        shortcut.insert("preferred_trigger", Variant::from(trigger));
    }
    let options = HashMap::from([("handle_token", Variant::from("brisa_bind"))]);
    let body = (&session, vec![(SHORTCUT, shortcut)], "", options);
    let bound = request(&connection, &sender, "brisa_bind", "BindShortcuts", &body).await?;
    send(PortalEvent::Bound(bound_trigger(bound)));

    while let Some(message) = next(&mut signals).await {
        let message = message?;
        let event = match message.header().member().map(|member| member.as_str()) {
            Some("Activated") => {
                let (handle, id, _, options): (OwnedObjectPath, String, u64, HashMap<String, OwnedVariant>) =
                    message.body().deserialize()?;
                (handle == session && id == SHORTCUT).then(|| PortalEvent::Activated(text(options.get("activation_token"))))
            }
            Some("ShortcutsChanged") => {
                let (handle, shortcuts): (OwnedObjectPath, Shortcuts) = message.body().deserialize()?;
                (handle == session).then(|| PortalEvent::Bound(trigger(shortcuts)))
            }
            _ => None,
        };
        if let Some(event) = event
            && !send(event)
        {
            return Ok(());
        }
    }
    Err(zbus::Error::Failure("the portal connection closed".to_string()))
}

async fn request<B>(
    connection: &Connection,
    sender: &str,
    token: &str,
    method: &str,
    body: &B,
) -> zbus::Result<HashMap<String, OwnedVariant>>
where
    B: serde::Serialize + zbus::DynamicType,
{
    let path = format!("{PATH}/request/{sender}/{token}");
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .member("Response")
        .path(path.as_str())
        .build()?;
    let mut responses = MessageStream::for_match_rule(rule, connection, None).await?;
    connection.call_method(Some(DESTINATION), PATH, Some(INTERFACE), method, body).await?;
    let message = next(&mut responses).await.ok_or_else(|| zbus::Error::Failure(format!("{method} got no answer")))??;
    let (code, results): (u32, HashMap<String, OwnedVariant>) = message.body().deserialize()?;
    if code != 0 {
        return Err(zbus::Error::Failure(format!("{method} was declined ({code})")));
    }
    Ok(results)
}

async fn next(stream: &mut MessageStream) -> Option<zbus::Result<Message>> {
    poll_fn(|context| Pin::new(&mut *stream).poll_next(context)).await
}

fn session_handle(created: &HashMap<String, OwnedVariant>) -> Option<OwnedObjectPath> {
    match created.get("session_handle").map(|value| &**value) {
        Some(Variant::Str(text)) => OwnedObjectPath::try_from(text.as_str().to_string()).ok(),
        Some(Variant::ObjectPath(path)) => Some(OwnedObjectPath::from(path.clone())),
        _ => None,
    }
}

fn bound_trigger(mut results: HashMap<String, OwnedVariant>) -> Option<String> {
    results.remove("shortcuts").and_then(|value| Shortcuts::try_from(value).ok()).and_then(trigger)
}

fn text(value: Option<&OwnedVariant>) -> Option<String> {
    match value.map(|value| &**value) {
        Some(Variant::Str(text)) if !text.as_str().is_empty() => Some(text.as_str().to_string()),
        _ => None,
    }
}

fn trigger(shortcuts: Shortcuts) -> Option<String> {
    shortcuts.into_iter().find(|(id, _)| id == SHORTCUT).and_then(|(_, properties)| text(properties.get("trigger_description")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = "/org/freedesktop/portal/desktop/session/1_42/brisa_session";

    fn response<B: serde::Serialize + zbus::DynamicType>(body: &B) -> HashMap<String, OwnedVariant> {
        let message = Message::signal("/org/freedesktop/portal/desktop/request/1_42/brisa", "org.freedesktop.portal.Request", "Response")
            .build(body)
            .unwrap();
        let (code, results): (u32, HashMap<String, OwnedVariant>) = message.body().deserialize().unwrap();
        assert_eq!(code, 0);
        results
    }

    #[test]
    fn sessions_come_as_a_string_or_an_object_path() {
        let as_string = response(&(0u32, HashMap::from([("session_handle", Variant::from(SESSION))])));
        assert_eq!(session_handle(&as_string).as_ref().map(|path| path.as_str()), Some(SESSION));
        let path = zbus::ObjectPath::try_from(SESSION).unwrap();
        let as_path = response(&(0u32, HashMap::from([("session_handle", Variant::from(path))])));
        assert_eq!(session_handle(&as_path).as_ref().map(|path| path.as_str()), Some(SESSION));
        assert_eq!(session_handle(&HashMap::new()), None);
    }

    #[test]
    fn bound_shortcuts_report_the_desktop_trigger() {
        let properties = HashMap::from([("description", Variant::from("Show")), ("trigger_description", Variant::from("Ctrl+Alt+Space"))]);
        let results = response(&(0u32, HashMap::from([("shortcuts", Variant::from(vec![(SHORTCUT, properties)]))])));
        assert_eq!(bound_trigger(results).as_deref(), Some("Ctrl+Alt+Space"));
        let other = HashMap::from([("trigger_description", Variant::from("F12"))]);
        let results = response(&(0u32, HashMap::from([("shortcuts", Variant::from(vec![("other", other)]))])));
        assert_eq!(bound_trigger(results), None);
    }

    #[test]
    fn activations_carry_the_token() {
        let path = zbus::ObjectPath::try_from(SESSION).unwrap();
        let options = HashMap::from([("activation_token", Variant::from("token_1"))]);
        let message = Message::signal(PATH, INTERFACE, "Activated").build(&(path, SHORTCUT, 7u64, options)).unwrap();
        let (handle, id, _, options): (OwnedObjectPath, String, u64, HashMap<String, OwnedVariant>) = message.body().deserialize().unwrap();
        assert_eq!((handle.as_str(), id.as_str()), (SESSION, SHORTCUT));
        assert_eq!(text(options.get("activation_token")).as_deref(), Some("token_1"));
    }
}
