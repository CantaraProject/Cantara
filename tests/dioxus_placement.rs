//! Whether a page survives that a part of it disappears while what comes after
//! it is built differently.
//!
//! Dioxus 0.8.0-alpha.4 panics then, and the program with it: unticking the
//! first of two translations of the Bible was enough. Cantara builds on a copy
//! that does not, see `docs/specs/0009-dioxus-alpha-exit.md`. This goes through
//! every pair of what may disappear and what may follow, so that a later
//! version of Dioxus is only taken if it has been mended as well.

#![allow(non_camel_case_types, non_snake_case)]

use dioxus::dioxus_vdom::{BorrowedAttributeValue, ElementId, WriteMutations};
use dioxus::prelude::*;
use std::collections::HashMap;

// ── A page to draw on ────────────────────────────────────────────────────────

#[derive(Default)]
struct Node {
    /// Empty for a text.
    tag: String,
    text: String,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// As much of a browser's document as it takes to see where a node ends up.
struct Page {
    nodes: Vec<Node>,
    stack: Vec<usize>,
    known: HashMap<ElementId, usize>,
}

impl Page {
    fn new() -> Self {
        Page {
            nodes: vec![Node::default()],
            stack: Vec::new(),
            known: HashMap::from([(ElementId::ROOT, 0)]),
        }
    }

    fn add(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("a node on the stack")
    }

    fn take(&mut self, count: usize) -> Vec<usize> {
        self.stack.split_off(self.stack.len() - count)
    }

    fn detach(&mut self, node: usize) {
        if let Some(parent) = self.nodes[node].parent.take() {
            self.nodes[parent].children.retain(|child| *child != node);
        }
    }

    /// Puts nodes before (0) or after (1) another.
    fn insert(&mut self, beside: usize, after: usize, nodes: Vec<usize>) {
        for node in &nodes {
            self.detach(*node);
        }
        let parent = self.nodes[beside].parent.expect("a node on the page");
        let siblings = &self.nodes[parent].children;
        let at = siblings.iter().position(|child| *child == beside);
        let at = at.expect("a child of its parent") + after;
        self.nodes[parent]
            .children
            .splice(at..at, nodes.iter().copied());
        for node in nodes {
            self.nodes[node].parent = Some(parent);
        }
    }

    fn copy(&mut self, node: usize) -> usize {
        let children = self.nodes[node].children.clone();
        let copy = self.add(Node {
            tag: self.nodes[node].tag.clone(),
            text: self.nodes[node].text.clone(),
            ..Node::default()
        });
        for child in children {
            let child = self.copy(child);
            self.nodes[child].parent = Some(copy);
            self.nodes[copy].children.push(child);
        }
        copy
    }

    fn written(&self, node: usize) -> String {
        let Node {
            tag,
            text,
            children,
            ..
        } = &self.nodes[node];
        let inner: String = children.iter().map(|child| self.written(*child)).collect();
        match tag.is_empty() {
            true => format!("{text}{inner}"),
            false => format!("<{tag}>{inner}</{tag}>"),
        }
    }
}

impl WriteMutations for Page {
    fn push_id(&mut self, id: ElementId) {
        self.stack.push(self.known[&id]);
    }
    fn child(&mut self, index: usize) {
        let node = self.take(1)[0];
        self.stack.push(self.nodes[node].children[index]);
    }
    fn pop(&mut self) {
        self.take(1);
    }
    fn create_element(&mut self, tag: &str, _: Option<&str>) {
        let node = self.add(Node {
            tag: tag.to_string(),
            ..Node::default()
        });
        self.stack.push(node);
    }
    fn create_text(&mut self, value: &str) {
        let node = self.add(Node {
            text: value.to_string(),
            ..Node::default()
        });
        self.stack.push(node);
    }
    fn clone(&mut self) {
        let node = self.take(1)[0];
        let copy = self.copy(node);
        self.stack.push(copy);
    }
    fn append_children(&mut self, m: usize) {
        let nodes = self.take(m);
        let parent = self.top();
        for node in nodes {
            self.detach(node);
            self.nodes[node].parent = Some(parent);
            self.nodes[parent].children.push(node);
        }
    }
    fn replace_with(&mut self, m: usize) {
        let nodes = self.take(m);
        let old = self.take(1)[0];
        self.insert(old, 0, nodes);
        self.detach(old);
    }
    fn insert_after(&mut self, m: usize) {
        let nodes = self.take(m);
        self.insert(self.top(), 1, nodes);
    }
    fn insert_before(&mut self, m: usize) {
        let nodes = self.take(m);
        self.insert(self.top(), 0, nodes);
    }
    fn set_attribute(&mut self, _: &str, _: Option<&str>, _: BorrowedAttributeValue<'_>) {}
    fn set_text(&mut self, value: &str) {
        let node = self.top();
        self.nodes[node].text = value.to_string();
    }
    fn add_event_listener(&mut self, _: &str) {}
    fn remove_event_listener(&mut self, _: &str) {}
    fn remove(&mut self) {
        let node = self.take(1)[0];
        self.detach(node);
    }
    fn set_id(&mut self, id: ElementId) {
        self.known.insert(id, self.top());
    }
}

// ── What is put side by side ─────────────────────────────────────────────────

static ON: GlobalSignal<bool> = Signal::global(|| true);

#[component]
fn Shown() -> Element {
    rsx! { u { "shown" } }
}

#[component]
fn Sometimes(on: bool) -> Element {
    rsx! {
        if on { u { "sometimes" } }
    }
}

#[component]
fn Wrapper(children: Element) -> Element {
    rsx! { {children} }
}

/// Defines a component for each way of being built differently, and a page for
/// each pair of something that may disappear and something that follows.
macro_rules! pages {
    (
        on = $on:ident;
        first { $($first:ident { $($before:tt)* })* }
        second $second:tt
    ) => {
        pages!(@each $on [$($first { $($before)* })*] $second);
    };
    (@each $on:ident [$($first:ident $before:tt)*] $second:tt) => {
        /// Every page with its name.
        fn pages() -> Vec<(&'static str, &'static str, fn() -> Element)> {
            let mut pages: Vec<(&'static str, &'static str, fn() -> Element)> = Vec::new();
            $( pages!(@first pages $on $first $before $second); )*
            pages
        }
    };
    (@first $pages:ident $on:ident $first:ident $before:tt { $($second:ident $after:tt)* }) => {
        $( pages!(@page $pages $on $first $before $second $after); )*
    };
    (@page $pages:ident $on:ident $first:ident { $($before:tt)* } $second:ident { $($after:tt)* }) => {{
        fn page() -> Element {
            let $on = ON();
            rsx! {
                main {
                    $($before)*
                    $($after)*
                }
            }
        }
        $pages.push((stringify!($first), stringify!($second), page));
    }};
}

#[component]
fn Swapped(on: bool) -> Element {
    rsx! {
        if on { p { "a" } } else { b { "b" } }
    }
}

#[component]
fn Longer(on: bool) -> Element {
    rsx! {
        for index in 0..(if on { 1 } else { 3 }) { i { "{index}" } }
    }
}

#[component]
fn Shorter(on: bool) -> Element {
    rsx! {
        for index in 0..(if on { 3 } else { 1 }) { i { "{index}" } }
    }
}

#[component]
fn Inner(on: bool) -> Element {
    rsx! {
        for index in 0..2 {
            if on { i { "{index}" } }
        }
    }
}

// Texts are no format strings here: a name in one is not found from inside a
// macro.
pages! {
    on = on;
    first {
        nothing_else { if on { small { "x" } } }
        another_element { if on { small { "x" } } else { b { "y" } } }
        fewer_elements { if on { small { "x" } s { "z" } } else { b { "y" } } }
        element_for_component { if on { Shown {} } else { b { "y" } } }
        component_for_element { if on { b { "y" } } else { Shown {} } }
        component { Sometimes { on } }
        list { for index in 0..(if on { 2 } else { 0 }) { small { {index.to_string()} } } }
        list_of_choices { for index in 0..2 { if on { small { {index.to_string()} } } } }
        option { {on.then(|| rsx! { small { "x" } })} }
        two_in_a_row { if on { small { "x" } } if !on { b { "y" } } }
        with_a_text { if on { small { "x" } } {on.to_string()} }
        with_an_element { if on { small { "x" } } hr {} }
    }
    second {
        plain { Swapped { on } Longer { on } }
        longer { if true { Longer { on } } }
        shorter { if true { Shorter { on } } }
        swapped { for _ in 0..1 { Swapped { on } } }
        inner { Inner { on } }
        wrapped { Wrapper { Wrapper { Swapped { on } Inner { on } } } }
        in_an_option { {Some(()).map(|()| rsx! { for index in 0..2 { if on { i { {index.to_string()} } } } })} }
        before_an_element { if true { Longer { on } } hr {} }
    }
}

// ── The tests ────────────────────────────────────────────────────────────────

fn set(dom: &VirtualDom, on: bool) {
    dom.in_scope(ScopeId::ROOT, || *ON.write() = on);
}

/// The page as it is when it is built like this from the start.
fn fresh(page: fn() -> Element, on: bool) -> String {
    let mut dom = VirtualDom::new(page);
    set(&dom, on);
    let mut drawn = Page::new();
    dom.rebuild(&mut drawn);
    drawn.written(0)
}

#[test]
fn a_page_changes_in_two_places_at_once() {
    let mut wrong = Vec::new();
    for (first, second, page) in pages() {
        for start in [true, false] {
            let survived = std::panic::catch_unwind(|| {
                let mut dom = VirtualDom::new(page);
                set(&dom, start);
                let mut drawn = Page::new();
                dom.rebuild(&mut drawn);
                // There and back, twice.
                for turn in 1..=4 {
                    let on = start == (turn % 2 == 0);
                    set(&dom, on);
                    dom.render_immediate(&mut drawn);
                    assert_eq!(drawn.written(0), fresh(page, on));
                }
            });
            if survived.is_err() {
                wrong.push(format!("{first} before {second}, from {start}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} pages:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
