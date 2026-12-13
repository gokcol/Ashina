use super::*;
use crate::{
    annotations::{self, Annotation, Kind, Style},
    forms, navigation_edit as nav, review, review_tools, sanitize,
};
use lopdf::{Object, ObjectId, dictionary};

impl Document {
    pub(super) fn field_name(&self, index: i64) -> Result<String> {
        let fields = forms::fields(&self.bytes)?;
        Ok(fields[Self::index(index, fields.len())?].name.clone())
    }

    pub(super) fn field(&self, name: &str) -> Result<forms::Field> {
        let mut fields = forms::fields(&self.bytes)?
            .into_iter()
            .filter(|f| f.name == name);
        let field = fields.next().context("No field with this name")?;
        ensure!(fields.next().is_none(), "More than one field has this name");
        Ok(field)
    }

    pub(super) fn fill_field(&mut self, name: &str, value: &str) -> Result<()> {
        let field = self.field(name)?;
        self.change(
            "Filled form field",
            forms::fill(&self.bytes, field.id, value)?,
        )
    }

    pub(super) fn mark(&mut self, page: i64, area: [i64; 4], kind: Kind) -> Result<()> {
        let rect = self.rect(page, area)?;
        let mut mark = Annotation::new(page as usize - 1, rect, kind, Style::default());
        mark.object.review.created = review::timestamp();
        self.change("Added annotation", annotations::append(&self.bytes, &mark)?)
    }

    fn marks(&self) -> Result<Vec<Annotation>> {
        Ok(annotations::load(&content::editable(&self.bytes)?))
    }

    pub(super) fn comment_count(&self) -> Result<i64> {
        Ok(self
            .marks()?
            .iter()
            .filter(|a| review_tools::is_comment(a))
            .count() as i64)
    }

    fn comment(marks: &[Annotation], n: i64) -> Result<usize> {
        ensure!(n > 0, "Comment numbers start at 1");
        marks
            .iter()
            .enumerate()
            .filter(|(_, a)| review_tools::is_comment(a))
            .nth(n as usize - 1)
            .map(|(i, _)| i)
            .context("Managed review annotation not found")
    }

    pub(super) fn comment_text(&self, n: i64) -> Result<String> {
        let marks = self.marks()?;
        match &marks[Self::comment(&marks, n)?].kind {
            Kind::Text { text } | Kind::Note { text } => Ok(text.clone()),
            _ => anyhow::bail!("Select a note or a text box"),
        }
    }

    pub(super) fn edit_comment(
        &mut self,
        n: i64,
        edit: impl FnOnce(&mut Annotation) -> Result<()>,
    ) -> Result<()> {
        let mut marks = self.marks()?;
        let index = Self::comment(&marks, n)?;
        ensure!(!marks[index].object.locked, "This annotation is locked");
        edit(&mut marks[index])?;
        self.change(
            "Updated review thread",
            annotations::export(&self.bytes, &marks)?,
        )
    }

    pub(super) fn reply(&mut self, n: i64, author: &str, text: &str) -> Result<()> {
        ensure!(
            !text.trim().is_empty() && !author.trim().is_empty(),
            "Provide an author and a reply"
        );
        self.edit_comment(n, |a| {
            a.object.review.replies.push(review::Reply {
                author: author.into(),
                created: review::timestamp(),
                text: text.into(),
            });
            Ok(())
        })
    }

    pub(super) fn delete_comment(&mut self, n: i64) -> Result<()> {
        let mut marks = self.marks()?;
        let index = Self::comment(&marks, n)?;
        ensure!(!marks[index].object.locked, "This annotation is locked");
        marks.remove(index);
        self.change(
            "Removed annotation",
            annotations::export(&self.bytes, &marks)?,
        )
    }

    pub(super) fn strip_metadata(&mut self) -> Result<()> {
        let (bytes, _) = workflows::sharing_copy(
            &self.bytes,
            workflows::ShareOptions {
                metadata: true,
                comments: false,
                attachments: false,
            },
        )?;
        self.change("Removed document metadata", bytes)
    }

    pub(super) fn cleanup(
        &mut self,
        comments: bool,
        attachments: bool,
        hidden: bool,
    ) -> Result<()> {
        let options = sanitize::Options {
            comments,
            attachments,
            hidden,
            metadata: hidden,
            ..Default::default()
        };
        let (bytes, report) =
            sanitize::prepare(&self.bytes, options, |_, _| !self.cancel.is_cancelled())?;
        for warning in report.warnings {
            self.log(&warning);
        }
        self.change(
            if hidden {
                "Rebuilt visible pages"
            } else if comments {
                "Removed review annotations"
            } else {
                "Removed attachments"
            },
            bytes,
        )
    }

    pub(super) fn label(&self, page: i64) -> Result<String> {
        let index = Self::index(page, self.count)?;
        Ok(nav::labels(&self.bytes, index + 1)?[index].clone())
    }

    pub(super) fn bookmark_title(&self, n: i64) -> Result<String> {
        let bookmarks = nav::bookmarks(&self.bytes)?;
        Ok(bookmarks[Self::index(n, bookmarks.len())?].title.clone())
    }

    pub(super) fn add_bookmark(&mut self, title: &str, page: i64) -> Result<()> {
        let mut entries = nav::bookmarks(&self.bytes)?;
        entries.push(nav::Bookmark {
            title: title.into(),
            level: 0,
            page: Some(Self::index(page, self.count)?),
            source: None,
        });
        self.change("Added bookmark", nav::set_bookmarks(&self.bytes, &entries)?)
    }

    pub(super) fn rename_bookmark(&mut self, n: i64, title: &str) -> Result<()> {
        let mut entries = nav::bookmarks(&self.bytes)?;
        let index = Self::index(n, entries.len())?;
        entries[index].title = title.into();
        self.change(
            "Renamed bookmark",
            nav::set_bookmarks(&self.bytes, &entries)?,
        )
    }

    pub(super) fn web_link(&mut self, page: i64, area: [i64; 4], url: &str) -> Result<()> {
        ensure!(
            crate::form_design::valid_button_uri(url),
            "Enter an HTTP, HTTPS or mailto address"
        );
        self.link(page, area, LinkTarget::Web(url))
    }

    pub(super) fn page_link(&mut self, page: i64, area: [i64; 4], to: i64) -> Result<()> {
        self.link(page, area, LinkTarget::Page(self.page(to)?))
    }

    fn link(&mut self, page: i64, area: [i64; 4], target: LinkTarget<'_>) -> Result<()> {
        let [x, y, r, b] = self.rect(page, area)?;
        let transform = hayro::kurbo::Affine::new(self.geometry(page)?.1);
        let rect = transform.transform_rect_bbox(hayro::kurbo::Rect::new(
            x.into(),
            y.into(),
            r.into(),
            b.into(),
        ));
        let coords = [rect.x0, rect.y0, rect.x1, rect.y1].map(|n| Object::Real(n as f32));
        let mut doc = content::editable(&self.bytes)?;
        let pages = doc.get_pages();
        let id = pages[&self.page(page)?];
        let mut link = dictionary! {"Type"=>"Annot","Subtype"=>"Link","Rect"=>coords.to_vec(),"Border"=>vec![0.into(),0.into(),0.into()]};
        match target {
            LinkTarget::Web(url) => link.set(
                "A",
                dictionary! {"S"=>"URI","URI"=>Object::string_literal(url)},
            ),
            LinkTarget::Page(p) => link.set(
                "Dest",
                vec![Object::Reference(pages[&p]), Object::Name(b"Fit".to_vec())],
            ),
        }
        let mut entries = page_annotations(&doc, id)?;
        entries.push(Object::Reference(doc.add_object(link)));
        doc.get_dictionary_mut(id)?.set("Annots", entries);
        self.change("Added link", content::serialize(&mut doc)?)
    }

    pub(super) fn remove_links(&mut self) -> Result<()> {
        let mut doc = content::editable(&self.bytes)?;
        for id in doc.get_pages().into_values() {
            self.check()?;
            let mut entries = page_annotations(&doc, id)?;
            let before = entries.len();
            entries.retain(|entry| {
                doc.dereference(entry)
                    .and_then(|(_, obj)| obj.as_dict())
                    .and_then(|dict| dict.get(b"Subtype"))
                    .and_then(Object::as_name)
                    .ok()
                    != Some(b"Link")
            });
            if entries.len() != before {
                doc.get_dictionary_mut(id)?.set("Annots", entries);
            }
        }
        self.change("Removed links", content::serialize(&mut doc)?)
    }
}
enum LinkTarget<'a> {
    Web(&'a str),
    Page(u32),
}

// Page arrays may be indirect or shared. Always write a fresh array to the
// target page so adding a link cannot change another page's annotations.
fn page_annotations(doc: &lopdf::Document, id: ObjectId) -> Result<Vec<Object>> {
    match doc.get_dictionary(id)?.get(b"Annots") {
        Ok(obj) => Ok(doc.dereference(obj)?.1.as_array()?.clone()),
        Err(_) => Ok(vec![]),
    }
}
