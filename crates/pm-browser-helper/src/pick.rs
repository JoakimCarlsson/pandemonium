//! Picking an element of a page.
//!
//! A script runs in a scripting world the page cannot see and outlines the
//! element under the pointer; a click reports the element through a binding
//! only that world can call. The helper then asks the page's own world which
//! component rendered the element, and reports it as [`Event::Picked`].
//! Everything the page says is untrusted: every field is cut to a size a prompt
//! can take. Everything here runs on the engine's UI thread.

use std::cell::RefCell;
use std::collections::HashMap;

use pm_browser::wire::{Event, PickedElement};
use serde_json::{Value, json};

use crate::console::one_line;
use crate::control::Reporter;
use crate::{cdp, state};

/// The script that outlines the element under the pointer and reports a click.
const SCRIPT: &str = include_str!("../assets/pick.js");

/// The script that reads the component of the marked element from the page's own world.
const COMPONENT: &str = include_str!("../assets/component.js");

/// The name of the scripting world the script runs in.
pub const WORLD: &str = "pm-pick";

/// The name of the function that world reports through.
const BINDING: &str = "__pmPicked";

/// The attribute that marks the element picked.
const MARK: &str = "data-pm-picked";

thread_local! {
    /// The scripting context the picker runs in, by page, while the mode is on.
    static CONTEXTS: RefCell<HashMap<u32, i64>> = RefCell::new(HashMap::new());
}

/// Name and value pairs as a page gave them, kept short and without repeats; `skip` names are left out.
fn pairs_of(pairs: &Value, most: usize, skip: &[&str]) -> Vec<(String, String)> {
    let mut seen: Vec<String> = skip.iter().map(ToString::to_string).collect();
    let mut kept = Vec::new();
    for pair in pairs.as_array().map(Vec::as_slice).unwrap_or_default() {
        if kept.len() >= most {
            break;
        }
        let name = one_line(pair.get(0).and_then(Value::as_str).unwrap_or_default(), 60);
        if name.is_empty() || seen.contains(&name) {
            continue;
        }
        seen.push(name.clone());
        let value = one_line(pair.get(1).and_then(Value::as_str).unwrap_or_default(), 400);
        kept.push((name, value));
    }
    kept
}

/// A number the page gave, or zero when it gave something else.
fn number(value: &Value) -> f64 {
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .unwrap_or(0.0)
}

/// What the picker script reported about an element and what the page's own scripts said about its component, as the element is told on: every field cut to a size a prompt can take.
fn limited(element: &Value, component: &Value) -> PickedElement {
    let text = |name: &str, most: usize| {
        one_line(
            element
                .get(name)
                .and_then(Value::as_str)
                .unwrap_or_default(),
            most,
        )
    };
    let named = component
        .get("name")
        .and_then(Value::as_str)
        .map(|name| one_line(name, 100));
    PickedElement {
        selector: text("selector", 600),
        tag: text("tag", 40),
        attributes: pairs_of(
            element.get("attributes").unwrap_or(&Value::Null),
            60,
            &[MARK],
        ),
        text: text("text", 2000),
        styles: pairs_of(element.get("styles").unwrap_or(&Value::Null), 40, &[]),
        width: number(element.get("width").unwrap_or(&Value::Null)),
        height: number(element.get("height").unwrap_or(&Value::Null)),
        props: if named.is_some() {
            pairs_of(component.get("props").unwrap_or(&Value::Null), 10, &[])
        } else {
            Vec::new()
        },
        component: named.unwrap_or_default(),
        url: text("url", 500),
        title: text("title", 200),
    }
}

/// Tells the window the mode ended without a pick.
fn nothing(reporter: &Reporter, page: u32) {
    reporter.send(&Event::Picked {
        page,
        element: None,
    });
}

/// Turns pick mode on in `page`; the window is told with [`Event::Picked`] when an element was clicked, when the reader pressed Escape, or when the mode could not start.
///
/// A sealed page and developer tools take no part.
pub fn start(reporter: &Reporter, page: u32) {
    if !state::with(page, |state| !state.sealed && !state.tools) {
        return;
    }
    cdp::fire(
        page,
        "Runtime.addBinding",
        &json!({ "name": BINDING, "executionContextName": WORLD }),
    );
    let reporter = reporter.clone();
    cdp::send(page, "Page.getFrameTree", &json!({}), move |tree| {
        let frame = tree.ok().and_then(|tree| {
            tree.pointer("/frameTree/frame/id")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        });
        let Some(frame) = frame else {
            nothing(&reporter, page);
            return;
        };
        let params = json!({ "frameId": frame, "worldName": WORLD });
        cdp::send(page, "Page.createIsolatedWorld", &params, move |world| {
            let context = world
                .ok()
                .and_then(|world| world.get("executionContextId").and_then(Value::as_i64));
            let Some(context) = context else {
                nothing(&reporter, page);
                return;
            };
            CONTEXTS.with(|contexts| contexts.borrow_mut().insert(page, context));
            let params = json!({ "contextId": context, "expression": SCRIPT });
            cdp::send(page, "Runtime.evaluate", &params, move |done| {
                let threw = done
                    .as_ref()
                    .map_or(true, |done| done.get("exceptionDetails").is_some());
                if threw {
                    CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
                    nothing(&reporter, page);
                }
            });
        });
    });
}

/// Turns pick mode off in `page`.
pub fn stop(page: u32) {
    let context = CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
    if let Some(context) = context {
        cdp::fire(
            page,
            "Runtime.evaluate",
            &json!({
                "contextId": context,
                "expression": "window.__pmPick && window.__pmPick.stop(true);",
            }),
        );
    }
}

/// Handles an event of `page`'s protocol: the picker script reporting through its binding.
pub fn heard(reporter: &Reporter, page: u32, method: &str, params: &Value) {
    if method != "Runtime.bindingCalled"
        || params.get("name").and_then(Value::as_str) != Some(BINDING)
    {
        return;
    }
    let context = params.get("executionContextId").and_then(Value::as_i64);
    let waiting = CONTEXTS.with(|contexts| contexts.borrow().get(&page).copied());
    if context.is_none() || context != waiting {
        return;
    }
    CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
    let found: Value = params
        .get("payload")
        .and_then(Value::as_str)
        .and_then(|payload| serde_json::from_str(payload).ok())
        .unwrap_or(Value::Null);
    let Some(element) = found.get("element").cloned() else {
        nothing(reporter, page);
        return;
    };
    let reporter = reporter.clone();
    cdp::send(
        page,
        "Runtime.evaluate",
        &json!({ "expression": COMPONENT, "returnByValue": true }),
        move |reply| {
            let component = reply
                .ok()
                .and_then(|reply| reply.pointer("/result/value").cloned())
                .unwrap_or(Value::Null);
            reporter.send(&Event::Picked {
                page,
                element: Some(Box::new(limited(&element, &component))),
            });
        },
    );
}

/// Forgets the mode of `page`, which closed.
pub fn forget(page: u32) {
    CONTEXTS.with(|contexts| contexts.borrow_mut().remove(&page));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a page said is cut, repeated names and the mark are dropped, and the component comes along.
    #[test]
    fn picked_elements_are_limited() {
        let element = json!({
            "selector": "div#a > p",
            "tag": "p",
            "attributes": [["id", "a"], ["data-pm-picked", ""], ["id", "again"], ["class", "x\n y"]],
            "text": "  hello \n world ",
            "styles": [["color", "red"]],
            "width": 10.5,
            "height": "tall",
            "url": "http://a.test/",
            "title": "T",
        });
        let component = json!({"name": "Card", "props": [["title", "\"hi\""]]});
        let picked = limited(&element, &component);
        assert_eq!(picked.text, "hello world");
        assert_eq!(
            picked.attributes,
            vec![
                ("id".to_string(), "a".to_string()),
                ("class".to_string(), "x y".to_string())
            ]
        );
        assert!((picked.width - 10.5).abs() < f64::EPSILON);
        assert!(picked.height.abs() < f64::EPSILON);
        assert_eq!(picked.component, "Card");
        assert_eq!(picked.props.len(), 1);
        assert!(limited(&element, &Value::Null).component.is_empty());
    }
}
