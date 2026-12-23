//! View-only XFA preview. Fixed forms keep their PDF pages. For dynamic forms,
//! read visible template text and saved scalar values in document order.
//! Never interpret actions, fetch references, or modify XML or appearances.
use anyhow::{Context, Result, ensure};
use lopdf::{Dictionary, Document, ObjectId};
use roxmltree::{Document as Xml, Node, ParsingOptions};
use std::collections::{HashMap, HashSet};

const LIMIT: usize = 8 * 1024 * 1024;

pub(crate) const READ_ONLY: &str = "XFA forms are view-only in Ashina.";

#[derive(Debug, Default)]
pub struct Preview {
    pub dynamic: bool,
    pub partial: bool,
    pub items: Vec<Item>,
}
#[derive(Debug, PartialEq)]
pub enum Item {
    Text { text: String, heading: bool },
    Field { label: String, value: String },
}

fn acroform(doc: &Document) -> Option<&Dictionary> {
    let form = doc.catalog().ok()?.get(b"AcroForm").ok()?;
    doc.dereference(form).ok()?.1.as_dict().ok()
}

pub(crate) fn present(doc: &Document) -> bool {
    acroform(doc).is_some_and(|form| form.has(b"XFA"))
}

fn xml(bytes: &[u8]) -> Result<Xml<'_>> {
    let text = std::str::from_utf8(bytes).context("Expected UTF-8 XFA data")?;
    ensure!(
        !text.contains("<!DOCTYPE"),
        "DTD declarations are not supported in XFA"
    );
    let tree = Xml::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: 150_000,
        },
    )?;
    for leaf in tree.descendants().filter(|n| !n.has_children()) {
        ensure!(
            leaf.ancestors().take(65).count() <= 64,
            "XFA nesting limit exceeded"
        );
    }
    Ok(tree)
}

fn packet(doc: &Document, id: ObjectId) -> Result<Vec<u8>> {
    let stream = doc.get_object(id)?.as_stream()?;
    ensure!(
        !stream.dict.has(b"F"),
        "External XFA streams are not supported"
    );
    Ok(stream.get_plain_content_with_limit(LIMIT)?)
}

fn requires_layout(tree: &Xml<'_>) -> bool {
    tree.descendants().any(|n| {
        n.has_tag_name("dynamicRender")
            && n.text()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("required"))
    })
}

struct Packets {
    data: Option<ObjectId>,
    template: Option<ObjectId>,
    needs_layout: bool,
}

fn packets(doc: &Document, form: &Dictionary) -> Result<Packets> {
    let mut needs_layout = doc
        .catalog()?
        .get(b"NeedsRendering")
        .ok()
        .map(|v| doc.dereference(v)?.1.as_bool())
        .transpose()?
        .unwrap_or(false);
    let (id, xfa) = doc.dereference(form.get(b"XFA")?)?;
    if xfa.as_stream().is_ok() {
        return Ok(Packets {
            data: Some(id.context("Missing XFA stream reference")?),
            template: id,
            needs_layout,
        });
    }
    let array = xfa.as_array().context("Invalid XFA packet list")?;
    ensure!(
        array.len() <= 128 && array.len() % 2 == 0,
        "Invalid XFA packet count"
    );
    let mut ids = HashMap::new();
    let mut streams = HashSet::new();
    for pair in array.chunks_exact(2) {
        let name = pair[0].as_str()?;
        let id = pair[1].as_reference()?;
        ensure!(
            ids.insert(name, id).is_none() && streams.insert(id),
            "Repeated XFA packet"
        );
    }
    if let Some(&id) = ids.get(b"config".as_slice()) {
        needs_layout |= requires_layout(&xml(&packet(doc, id)?)?);
    }
    Ok(Packets {
        data: ids.get(b"datasets".as_slice()).copied(),
        needs_layout,
        template: ids.get(b"template".as_slice()).copied(),
    })
}

fn child<'a>(n: Node<'a, 'a>, tag: &str) -> Option<Node<'a, 'a>> {
    n.children().find(|c| c.has_tag_name(tag))
}

fn dataset<'a>(tree: &'a Xml<'a>) -> Result<Node<'a, 'a>> {
    let root = tree.root_element();
    let mut candidates = root
        .children()
        .chain(std::iter::once(root))
        .filter(|n| n.has_tag_name("datasets"));
    let data = candidates.next().context("Missing XFA datasets element")?;
    let mut values = data.children().filter(|n| n.has_tag_name("data"));
    let values_root = values.next().context("Missing XFA data element")?;
    ensure!(
        candidates.next().is_none() && values.next().is_none(),
        "Ambiguous XFA data"
    );
    Ok(values_root)
}

fn key(parent: &str, name: &str, index: usize) -> Result<String> {
    ensure!(
        parent.len() + name.len() < 2048 && !name.contains(['.', '[', ']']),
        "Unsupported XFA field path"
    );
    Ok(format!("{parent}/{name}[{index}]"))
}

/// Parse the packets only in the viewer worker. A damaged packet must never
/// prevent the user from opening the original PDF pages.
pub(crate) fn preview(doc: &Document) -> Preview {
    parse(doc).unwrap_or_else(|_| Preview {
        partial: true,
        ..Default::default()
    })
}

fn parse(doc: &Document) -> Result<Preview> {
    let form = acroform(doc).context("Missing AcroForm")?;
    let packets = packets(doc, form)?;
    let bytes = packet(doc, packets.template.context("Missing XFA template")?)?;
    let tree = xml(&bytes)?;
    let root = tree.root_element();
    let template = if root.has_tag_name("template") {
        root
    } else {
        child(root, "template").context("Missing XFA template")?
    };
    let fixed = form
        .get(b"Fields")
        .ok()
        .and_then(|f| doc.dereference(f).ok())
        .and_then(|(_, a)| a.as_array().ok())
        .is_some_and(|a| !a.is_empty());
    // Designer's defaultPDFRenderFormat is a preference, not proof the PDF
    // needs layout. For example, the IRS W-4 already includes its own pages.
    let dynamic = !fixed || packets.needs_layout || requires_layout(&tree);
    let mut layout = Layout {
        view: Preview {
            dynamic,
            partial: template.descendants().any(|n| n.has_tag_name("script")),
            items: Vec::new(),
        },
        remaining: 32_768,
        budget: LIMIT,
    };
    let data_bytes = packets
        .data
        .filter(|i| Some(*i) != packets.template)
        .map(|i| packet(doc, i))
        .transpose()?;
    let data_tree = data_bytes.as_deref().map(xml).transpose()?;
    let mut data = Records::default();
    if let Some(t) = data_tree.as_ref() {
        data.index(dataset(t)?, "")?;
    } else if child(root, "datasets").is_some() {
        data.index(dataset(&tree)?, "")?;
    }
    layout.collect(&data, template, "", "")?;
    if layout.view.items.is_empty() {
        layout.view.partial = true;
    }
    Ok(layout.view)
}

#[derive(Default)]
struct Records<'a> {
    nodes: HashMap<String, Node<'a, 'a>>,
    counts: HashMap<(String, String), usize>,
}
impl<'a> Records<'a> {
    fn index(&mut self, parent: Node<'a, 'a>, path: &str) -> Result<()> {
        for node in parent.children().filter(Node::is_element) {
            let name = node.tag_name().name();
            let count = self.counts.entry((path.into(), name.into())).or_default();
            let k = key(path, name, *count)?;
            *count += 1;
            ensure!(self.nodes.len() < 16384, "Too many XFA records");
            ensure!(
                self.nodes.insert(k.clone(), node).is_none(),
                "Ambiguous XFA value"
            );
            self.index(node, &k)?;
        }
        Ok(())
    }
}

// A record can repeat a large subtree. Bound both work and total expanded text.
struct Layout {
    view: Preview,
    remaining: usize,
    budget: usize,
}
impl Layout {
    fn text(&mut self, node: Node<'_, '_>) -> Result<String> {
        self.budget = self
            .budget
            .checked_sub(node.range().len())
            .context("XFA text limit")?;
        let mut result = String::new();
        for t in node.descendants() {
            if t.has_tag_name("br") || t.has_tag_name("p") {
                result.push('\n');
            } else if t.is_text()
                && !t
                    .ancestors()
                    .any(|a| matches!(a.tag_name().name(), "script" | "style" | "image"))
            {
                result.push_str(t.text().unwrap_or_default());
            }
        }
        ensure!(result.len() <= 65536, "XFA text too long");
        Ok(result.trim().to_owned())
    }

    fn collect(
        &mut self,
        data: &Records<'_>,
        parent: Node<'_, '_>,
        path: &str,
        record: &str,
    ) -> Result<()> {
        let mut indices = HashMap::new();
        for n in parent.children().filter(Node::is_element) {
            self.remaining = self
                .remaining
                .checked_sub(1)
                .context("XFA form too complex")?;
            let hidden = matches!(
                n.attribute("presence"),
                Some("hidden" | "invisible" | "inactive")
            );
            // A hidden sibling still occupies its data slot. Skipping it
            // before indexing would show its value under the next label.
            if hidden && !matches!(n.tag_name().name(), "subform" | "field" | "exclGroup") {
                continue;
            }
            match n.tag_name().name() {
                "draw" => {
                    if let Some(value) = child(n, "value") {
                        let text = self.text(value)?;
                        if !text.is_empty() {
                            let heading = child(n, "font")
                                .is_some_and(|v| v.attribute("weight") == Some("bold"));
                            self.view.items.push(Item::Text { text, heading });
                        } else {
                            self.view.partial = true;
                        }
                    }
                    continue;
                }
                "subform" | "field" | "exclGroup" => {}
                "area" | "subformSet" => {
                    self.collect(data, n, path, record)?;
                    continue;
                }
                _ => continue,
            }
            let field = n.has_tag_name("field") || n.has_tag_name("exclGroup");
            let name = n.attribute("name").unwrap_or_default();
            ensure!(name.len() <= 1024, "XFA field name too long");
            let bind = child(n, "bind")
                .and_then(|b| b.attribute("match"))
                .unwrap_or("once");
            let base = match bind {
                "global" => record,
                "none" | "once" => path,
                _ => {
                    self.view.partial = true;
                    continue;
                }
            };
            let named = !name.is_empty() && bind != "none";
            let repeats = if named && !field && child(n, "occur").is_some() {
                let available = data
                    .counts
                    .get(&(base.into(), name.into()))
                    .copied()
                    .unwrap_or(0);
                let min = child(n, "occur")
                    .and_then(|o| o.attribute("min"))
                    .and_then(|m| m.parse::<usize>().ok())
                    .unwrap_or(1);
                available.max(min)
            } else {
                1
            };
            ensure!(repeats <= 512, "Too many repeated records");
            for _ in 0..repeats {
                self.remaining = self
                    .remaining
                    .checked_sub(1)
                    .context("XFA form too complex")?;
                let target = if named {
                    let count = indices.entry(name).or_default();
                    let k = key(base, name, if bind == "global" { 0 } else { *count })?;
                    *count += 1;
                    k
                } else {
                    base.to_owned()
                };
                if hidden {
                    continue;
                }
                if field {
                    self.field(
                        n,
                        if named {
                            data.nodes.get(&target).copied()
                        } else {
                            None
                        },
                    )?;
                } else {
                    self.collect(
                        data,
                        n,
                        &target,
                        if record.is_empty() { &target } else { record },
                    )?;
                }
            }
        }
        Ok(())
    }

    fn field(&mut self, n: Node<'_, '_>, saved: Option<Node<'_, '_>>) -> Result<()> {
        // Charge the entire field, including option lists, before expanding it.
        self.budget = self
            .budget
            .checked_sub(n.range().len())
            .context("XFA field limit")?;
        let ui = child(n, "ui");
        let kind = ui
            .and_then(|u| {
                u.children().find(|v| {
                    v.is_element() && !v.has_tag_name("extras") && !v.has_tag_name("picture")
                })
            })
            .map(|u| u.tag_name().name())
            .unwrap_or("");
        if ui.is_some_and(|u| child(u, "passwordEdit").is_some())
            || matches!(
                kind,
                "passwordEdit" | "button" | "imageEdit" | "signature" | "barcode"
            )
        {
            self.view.partial = true;
            return Ok(());
        }
        let label = child(n, "caption")
            .and_then(|c| child(c, "value"))
            .or_else(|| child(n, "assist").and_then(|a| child(a, "toolTip")))
            .map(|c| self.text(c))
            .transpose()?
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| n.attribute("name").unwrap_or("Field").replace('_', " "));
        let mut value = if let Some(v) = saved {
            if v.children().any(|n| n.is_element())
                || v.attributes()
                    .any(|a| matches!(a.name(), "href" | "contentType"))
            {
                self.view.partial = true;
                return Ok(());
            }
            self.text(v)?
        } else if let Some(v) = child(n, "value") {
            self.text(v)?
        } else {
            String::new()
        };
        if matches!(kind, "choiceList" | "checkButton") {
            let mut lists = n.children().filter(|c| c.has_tag_name("items"));
            let first = lists.next();
            let second = lists.next();
            if kind == "choiceList" {
                if let (Some(a), Some(b)) = (first, second) {
                    let (codes, labels) = if a.attribute("save") == Some("1") {
                        (a, b)
                    } else {
                        (b, a)
                    };
                    if let Some(i) = codes
                        .children()
                        .filter(Node::is_element)
                        .position(|v| v.text() == Some(&value))
                        && let Some(item) = labels.children().filter(Node::is_element).nth(i)
                    {
                        value = self.text(item)?;
                    }
                }
            } else {
                let mut states = first
                    .into_iter()
                    .flat_map(|l| l.children())
                    .filter(Node::is_element);
                let on = states.next().and_then(|n| n.text()).unwrap_or("1");
                let off = states.next().and_then(|n| n.text()).unwrap_or("0");
                if value == on {
                    value = "Checked".into();
                } else if value == off {
                    value = "Unchecked".into();
                }
            }
        }
        self.view.items.push(Item::Field { label, value });
        Ok(())
    }
}
