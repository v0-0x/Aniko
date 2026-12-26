//! Web pages for extensions to look through.

use std::collections::{BTreeMap, HashMap};

use dom_query::{Document, Matcher, NodeId, NodeRef};
use rquickjs::class::Trace;
use rquickjs::{Ctx, Exception, JsLifetime, Result};

/// A page. Its nodes go by their number, in the order they're written.
#[derive(Trace, JsLifetime)]
#[rquickjs::class]
pub struct Page {
    #[qjs(skip_trace)]
    document: Held<Document>,
    #[qjs(skip_trace)]
    nodes: Vec<Held<NodeId>>,
    #[qjs(skip_trace)]
    numbers: HashMap<Held<NodeId>, u32>,
}

/// Something that has nothing of JavaScript's in it.
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
struct Held<T>(T);

// SAFETY: these don't have the lifetime that this is about.
unsafe impl JsLifetime<'_> for Held<Document> {
    type Changed<'to> = Self;
}
// SAFETY: as above.
unsafe impl JsLifetime<'_> for Held<NodeId> {
    type Changed<'to> = Self;
}

impl Page {
    pub fn new(html: &str) -> Self {
        let document = Document::from(html);
        let root = document.root();
        let all = std::iter::once(root).chain(root.descendants_it());
        let nodes: Vec<_> = all.map(|node| Held(node.id)).collect();
        let numbers = nodes.iter().copied().zip(0..).collect();
        Self {
            document: Held(document),
            nodes,
            numbers,
        }
    }

    fn node(&self, number: u32) -> Option<NodeRef<'_>> {
        let id = self.nodes.get(number as usize)?;
        self.document.0.tree.get(&id.0)
    }

    fn number(&self, node: &NodeRef<'_>) -> Option<u32> {
        self.numbers.get(&Held(node.id)).copied()
    }

    fn numbers<'a>(&self, nodes: impl IntoIterator<Item = NodeRef<'a>>) -> Vec<u32> {
        let nodes = nodes.into_iter();
        nodes.filter_map(|node| self.number(&node)).collect()
    }
}

fn matcher(ctx: &Ctx<'_>, selector: &str) -> Result<Matcher> {
    let error = |_| Exception::throw_message(ctx, &format!("not a CSS selector: {selector}"));
    Matcher::new(selector).map_err(error)
}

#[rquickjs::methods]
impl Page {
    fn find(&self, ctx: Ctx<'_>, node: u32, selector: String) -> Result<Vec<u32>> {
        let matcher = matcher(&ctx, &selector)?;
        let below = self.node(node).into_iter().flat_map(|n| n.descendants());
        Ok(self.numbers(below.filter(|n| n.is_element() && n.is_match(&matcher))))
    }

    fn matches(&self, ctx: Ctx<'_>, node: u32, selector: String) -> Result<bool> {
        let matcher = matcher(&ctx, &selector)?;
        let node = self.node(node).filter(NodeRef::is_element);
        Ok(node.is_some_and(|n| n.is_match(&matcher)))
    }

    fn children(&self, node: u32) -> Vec<u32> {
        let node = self.node(node);
        self.numbers(node.into_iter().flat_map(|n| n.element_children()))
    }

    fn contents(&self, node: u32) -> Vec<u32> {
        let node = self.node(node);
        self.numbers(node.into_iter().flat_map(|n| n.children()))
    }

    fn parent(&self, node: u32) -> Option<u32> {
        let parent = self.node(node)?.parent().filter(NodeRef::is_element)?;
        self.number(&parent)
    }

    fn next(&self, node: u32) -> Option<u32> {
        self.number(&self.node(node)?.next_element_sibling()?)
    }

    fn prev(&self, node: u32) -> Option<u32> {
        self.number(&self.node(node)?.prev_element_sibling()?)
    }

    fn text(&self, node: u32) -> String {
        self.node(node)
            .map_or_else(String::new, |n| n.text().into())
    }

    fn html(&self, node: u32) -> String {
        let html = |n: NodeRef<'_>| n.inner_html().into();
        self.node(node).map_or_else(String::new, html)
    }

    #[qjs(rename = "outerHtml")]
    fn outer_html(&self, node: u32) -> String {
        self.node(node)
            .map_or_else(String::new, |n| n.html().into())
    }

    fn attrs(&self, node: u32) -> BTreeMap<String, String> {
        let attrs = self.node(node).map(|n| n.attrs()).unwrap_or_default();
        let named = attrs.into_iter();
        named
            .map(|a| (a.name.local.to_string(), a.value.into()))
            .collect()
    }
}
