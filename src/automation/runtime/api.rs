//! One declaration supplies the VM binding, browser, completion and reference.
use super::*;
use crate::{
    annotations::Kind, form_design, forms, header_footer as hf, navigation_edit as nav, redact,
    watermark,
};

#[derive(Clone, Copy, Debug)]
pub struct Function {
    pub group: &'static str,
    pub name: &'static str,
    pub parameters: &'static [(&'static str, &'static str)],
    pub result: &'static str,
    pub description: &'static str,
    pub example: &'static str,
}
impl Function {
    pub fn signature(&self) -> String {
        let args = self
            .parameters
            .iter()
            .map(|(arg, ty)| format!("{arg}: {ty}"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut signature = format!("doc.{}({args})", self.name);
        if !self.result.is_empty() {
            signature.push_str(&format!(" → {}", self.result));
        }
        signature
    }
    pub fn statement(&self) -> String {
        if self.result.is_empty() {
            format!("{};", self.example)
        } else {
            format!("print({});", self.example)
        }
    }
}
macro_rules! typ {
    (i64) => {
        "integer"
    };
    (str) => {
        "text"
    };
    (String) => {
        "text"
    };
    (bool) => {
        "bool"
    };
    () => {
        ""
    };
}
macro_rules! arg {
    () => {
        ()
    };
    (str) => {
        &str
    };
    ($t:ident) => {
        $t
    };
}
macro_rules! api {
    ($($group:literal { $(
        $name:ident($($arg:ident:$ty:ident),*) $(-> $ret:ident)?,
        $params:literal, $desc:literal, |$doc:ident| $body:expr;
    )+ })+) => {
        pub const FUNCTIONS:&[Function] = &[$($(Function {
            group:$group, name:stringify!($name), parameters:&[$((stringify!($arg),typ!($ty))),*],
            result:typ!($($ret)?), description:$desc, example:concat!("doc.",stringify!($name),"(",$params,")"),
        },)+)+];
        pub(super) fn register(engine:&mut Engine) {
            $($(engine.register_fn(stringify!($name), |pdf: &mut Handle, $($arg:arg!($ty)),*| -> ScriptResult<arg!($($ret)?)> {
                pdf.call(|$doc| $body)
            });)+)+
        }
    }
}

api! {
"Inspect" {
    page_count() -> i64, "", "Number of pages in the working copy, including your edits.", |d| Ok(d.count as i64);
    file_size() -> i64, "", "Current size in bytes before password protection.", |d| Ok(d.bytes.len() as i64);
    page_width(page:i64) -> i64, "1", "Displayed width in whole PDF points after cropping and rotation.", |d| Ok(d.geometry(page)?.0[2] as i64);
    page_height(page:i64) -> i64, "1", "Displayed height in whole PDF points.", |d| Ok(d.geometry(page)?.0[3] as i64);
    page_label(page:i64) -> String, "1", "Read the navigation label of a page.", |d| d.label(page);
    has_text() -> bool, "", "Does any page contain searchable text?", |d| d.find(None);
    has_forms() -> bool, "", "Check whether the document has form fields.", |d| Ok(!forms::fields(&d.bytes)?.is_empty());
    has_image() -> bool, "", "Has an image been selected in Resources?", |d| Ok(d.image.is_some());
    has_reference() -> bool, "", "Has a reference PDF been selected in Resources?", |d| Ok(d.reference.is_some());
}
"Pages" {
    extract_pages(pages:str), "\"1\"", "Keep only these pages in the requested order. Drops document-level trees such as bookmarks.", |d| d.extract(pages);
    delete_pages(pages:str), "\"2\"", "Remove a range such as 2,4-6. At least one page must remain.", |d| d.apply("Deleted pages",pages::Operation::Delete(d.range(pages,false)?));
    reorder_pages(order:str), "\"2,1\"", "Use every page once, in the order given. Commas and ascending ranges are accepted.", |d| d.apply("Reordered pages",pages::Operation::Reorder(d.order(order)?));
    reverse_pages(), "", "Reverse the entire page sequence.", |d| d.apply("Reversed pages",pages::Operation::Reorder((0..d.count).rev().collect()));
    move_page(page:i64,to:i64), "2, 1", "Move a page to its new one-based position.", |d| d.move_page(page,to);
    insert_blank(before:i64), "1", "Insert an A4 sheet before this page. Page count plus one appends.", |d| d.blank(before);
    append_blank(), "", "Add an A4 sheet at the end.", |d| d.blank(d.count as i64+1);
    insert_pdf(before:i64), "1", "Insert the PDF selected in Resources before a page.", |d| d.insert(before);
    append_pdf(), "", "Append all pages of the reference PDF from Resources.", |d| d.insert(d.count as i64+1);
    rotate(pages:str,clockwise:bool), "\"1\", true", "Turn selected pages by 90°. Use false for left or an empty range for all pages.", |d| d.apply("Rotated pages",pages::Operation::Rotate{pages:d.range(pages,true)?,clockwise});
    crop_pages(pages:str,margin:i64), "\"1\", 18", "Hide this many points on all four sides. Cropping does not redact.", |d| d.crop(pages,margin);
    reset_crop(pages:str), "\"1\"", "Restore full sheets. An empty range means all pages.", |d| d.apply("Reset crop",pages::Operation::ResetCrop(d.range(pages,true)?));
    resize_pages(pages:str,width:i64,height:i64), "\"1\", 595, 842", "Set sheet dimensions in points. Content stays at its original scale.", |d| d.resize(pages,width,height);
    pages_per_sheet(columns:i64,rows:i64), "2, 2", "Arrange pages on landscape A4 sheets. Flattens annotation and form appearances.", |d| d.nup(columns,rows);
}
"Text & OCR" {
    contains(text:str) -> bool, "\"CONFIDENTIAL\"", "Case-sensitive search in the current copy. OCR scans first.", |d| d.find(Some(text));
    page_text(page:i64) -> String, "1", "Read up to 8 KB of searchable text from a page. Larger results raise an error.", |d| d.page_text(page);
    count_text(text:str) -> i64, "\"Report\"", "Count non-overlapping, case-sensitive occurrences in extracted page text.", |d| d.count_text(text);
    find_page(text:str) -> i64, "\"Report\"", "First page with this exact text, or zero if absent.", |d| d.find_page(text);
    add_text(page:i64,text:str,x:i64,y:i64,width:i64,height:i64,size:i64), "1, \"Approved\", 48, 72, 230, 36, 14", "Add black, selectable page text in a box. All measurements are in points.", |d| d.add_text(page,text,[x,y,width,height],size);
    replace_text(find:str,replacement:str) -> i64, "\"Draft\", \"Final\"", "Replace exact matches inside editable text runs. Returns the count. No reflow or redaction.", |d| d.replace_text(find,replacement);
    ocr(), "", "Run local OCR where a page has fewer than 20 non-space characters.", |d| d.recognize(None);
    ocr_pages(pages:str), "\"1\"", "Run local OCR on the selected pages that need it.", |d| d.recognize(Some(d.range(pages,false)?));
}
"Forms" {
    field_count() -> i64, "", "Number of interactive fields.", |d| Ok(forms::fields(&d.bytes)?.len() as i64);
    field_name(index:i64) -> String, "1", "Read a field name by one-based position.", |d| d.field_name(index);
    has_field(name:str) -> bool, "\"Name\"", "Check for a field by exact name.", |d| Ok(forms::fields(&d.bytes)?.iter().any(|f| f.name==name));
    field_value(name:str) -> String, "\"Name\"", "Read a named field value.", |d| Ok(d.field(name)?.value);
    fill_field(name:str,value:str), "\"Name\", \"Alex Morgan\"", "Fill one named field and regenerate its appearance.", |d| d.fill_field(name,value);
    clear_form(), "", "Clear editable fields while retaining the form.", |d| d.change("Cleared form",form_design::clear(&d.bytes)?.0);
    flatten_form(), "", "Turn form appearances into static page content.", |d| d.change("Flattened form",form_design::flatten(&d.bytes)?.0);
}
"Review" {
    add_note(page:i64,x:i64,y:i64,text:str), "1, 36, 72, \"Please review\"", "Place an editable note at a point on the page.", |d| d.mark(page,[x,y,24,24],Kind::Note{text:text.into()});
    add_textbox(page:i64,x:i64,y:i64,width:i64,height:i64,text:str), "1, 48, 96, 220, 60, \"Review\"", "Add an editable text annotation.", |d| d.mark(page,[x,y,width,height],Kind::Text{text:text.into()});
    add_rectangle(page:i64,x:i64,y:i64,width:i64,height:i64), "1, 48, 72, 180, 48", "Outline an area with an editable rectangle.", |d| d.mark(page,[x,y,width,height],Kind::Rectangle);
    add_ellipse(page:i64,x:i64,y:i64,width:i64,height:i64), "1, 48, 72, 180, 48", "Draw an editable ellipse.", |d| d.mark(page,[x,y,width,height],Kind::Ellipse);
    highlight_text(text:str) -> i64, "\"Review\"", "Highlight case-sensitive search hits. Returns the number of matches.", |d| d.mark_text(text,false);
    comment_count() -> i64, "", "Count Ashina-managed review annotations, excluding document layers.", |d| d.comment_count();
    comment_text(index:i64) -> String, "1", "Read a managed note or text box by review position.", |d| d.comment_text(index);
    reply_to_comment(index:i64,author:str,text:str), "1, \"Reviewer\", \"Checked\"", "Add a reply to a managed review thread.", |d| d.reply(index,author,text);
    resolve_comment(index:i64,resolved:bool), "1, true", "Resolve or reopen a managed review annotation.", |d| d.edit_comment(index,|a| {a.object.review.resolved=resolved; Ok(())});
    delete_comment(index:i64), "1", "Delete a managed review annotation and its replies.", |d| d.delete_comment(index);
    remove_comments(), "", "Remove review annotations, including foreign comments and stamps. Retains fields and links.", |d| d.cleanup(true,false,false);
}
"Privacy" {
    redact_area(page:i64,x:i64,y:i64,width:i64,height:i64), "1, 48, 72, 160, 30", "Burn a black rectangle into a rasterized copy of this page. Inspect the result before sharing.", |d| d.redact_area(page,[x,y,width,height]);
    redact_text(text:str) -> i64, "\"CONFIDENTIAL\"", "Burn in case-sensitive search hits. Affected pages become images. Review scans and hidden data separately.", |d| d.mark_text(text,true);
    remove_metadata(), "", "Clear document metadata. Comments and attachments remain.", |d| d.strip_metadata();
    remove_attachments(), "", "Remove embedded attachments using sharing cleanup.", |d| d.cleanup(false,true,false);
    sanitize(), "", "Strip metadata, annotations and attachments and rebuild visible pages as images. Text and forms become static.", |d| d.cleanup(true,true,true);
    flatten_document(), "", "Render every page as a static image at 150 dpi.", |d| d.change("Flattened document",redact::flatten_document(&d.bytes,150.)?.0);
    protect(), "", "Encrypt the final PDF with the password in Resources. No password is stored in code. Cannot export PNGs in this run.", |d| {d.protect=true; Ok(())};
}
"Images" {
    image_count(page:i64) -> i64, "1", "Count directly editable images on the page.", |d| Ok(content::images(&d.bytes,d.page(page)?)?.len() as i64);
    add_image(page:i64,x:i64,y:i64,width:i64,height:i64), "1, 48, 72, 160, 80", "Place the image from Resources in a box on the page.", |d| d.add_image(page,[x,y,width,height]);
    replace_image(page:i64,index:i64), "1, 1", "Replace a directly editable image with the one selected in Resources.", |d| d.edit_image(page,index,true);
    delete_image(page:i64,index:i64), "1, 1", "Remove an image by its one-based position on the page.", |d| d.edit_image(page,index,false);
    extract_image(page:i64,index:i64), "1, 1", "Queue a directly editable image as a PNG for export after preview.", |d| d.extract_image(page,index);
    capture_area(page:i64,x:i64,y:i64,width:i64,height:i64), "1, 48, 72, 240, 120", "Capture a page region at 144 dpi as a PNG for export.", |d| d.capture(page,[x,y,width,height]);
}
"Navigation" {
    bookmark_count() -> i64, "", "Count entries at all outline levels.", |d| Ok(nav::bookmarks(&d.bytes)?.len() as i64);
    bookmark_title(index:i64) -> String, "1", "Read the title of a bookmark in outline order.", |d| d.bookmark_title(index);
    add_bookmark(title:str,page:i64), "\"Introduction\", 1", "Append a top-level bookmark.", |d| d.add_bookmark(title,page);
    rename_bookmark(index:i64,title:str), "1, \"Overview\"", "Rename a bookmark without changing its destination.", |d| d.rename_bookmark(index,title);
    remove_bookmarks(), "", "Remove the document outline.", |d| d.change("Removed bookmarks",nav::set_bookmarks(&d.bytes,&[])?);
    link_count() -> i64, "", "Count recognized page and web links.", |d| Ok(crate::navigation::links(&d.bytes)?.len() as i64);
    add_link(page:i64,x:i64,y:i64,width:i64,height:i64,url:str), "1, 48, 72, 120, 24, \"https://example.org\"", "Add a clickable web or mail link over an existing area. No web requests run.", |d| d.web_link(page,[x,y,width,height],url);
    add_page_link(page:i64,x:i64,y:i64,width:i64,height:i64,to:i64), "1, 48, 108, 120, 24, 1", "Add a clickable area leading to a page in this PDF.", |d| d.page_link(page,[x,y,width,height],to);
    remove_links(), "", "Remove link annotations while preserving other annotations.", |d| d.remove_links();
}
"Headers & marks" {
    add_header(text:str), "\"Report · {page} / {pages}\"", "Center a header on each page. Supports {page} and {pages}.", |d| d.stamp(text,hf::Position::TopCenter);
    add_footer(text:str), "\"Internal · {page}\"", "Center a footer on each page. Supports {page} and {pages}.", |d| d.stamp(text,hf::Position::BottomCenter);
    add_page_numbers(), "", "Number all pages at bottom center.", |d| d.process("Numbered pages",workflows::BatchOptions{numbers:true,..Default::default()});
    add_bates(prefix:str,start:i64,digits:i64), "\"AUD-\", 1, 6", "Add padded sequential Bates identifiers at bottom right.", |d| d.bates(prefix,start,digits);
    remove_headers_footers(), "", "Remove Ashina headers and footers, including page and Bates numbers.", |d| d.change("Removed headers and footers",hf::remove(&d.bytes,&hf::Kind::ALL)?.0);
    watermark(text:str,percent:i64), "\"DRAFT\", 20", "Stamp all pages at 5–100% opacity. Omit percent for 25%.", |d| d.watermark(text,percent);
    remove_watermarks(), "", "Remove watermarks added by Ashina.", |d| d.change("Removed watermarks",watermark::remove(&d.bytes)?.0);
}
"Properties" {
    title() -> String, "", "Read the document title.", |d| d.read_property(0);
    author() -> String, "", "Read the document author.", |d| d.read_property(1);
    subject() -> String, "", "Read the document subject.", |d| d.read_property(2);
    keywords() -> String, "", "Read document keywords.", |d| d.read_property(3);
    set_title(title:str), "\"Report\"", "Set or clear the document title.", |d| d.metadata(0,title);
    set_author(author:str), "\"Team\"", "Set or clear the author.", |d| d.metadata(1,author);
    set_subject(subject:str), "\"Review\"", "Set or clear the subject.", |d| d.metadata(2,subject);
    set_keywords(keywords:str), "\"PDF, review\"", "Set or clear keywords.", |d| d.metadata(3,keywords);
    compress(quality:str), "\"balanced\"", "Keep the smaller result. Use high, balanced, small, smaller or minimum.", |d| d.compress(quality);
}
"Compare" {
    compare_text() -> i64, "", "Compare words against the reference PDF. Returns changed groups and logs a summary. OCR scans first.", |d| d.compare(false);
    compare_visual() -> i64, "", "Compare rendered pages with the reference PDF. Returns changed regions and logs affected pages.", |d| d.compare(true);
}
}
