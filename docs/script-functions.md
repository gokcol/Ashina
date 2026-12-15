# Ashina Rhai function reference

[Script Library and workflow guide](automations.md)

Each example operates on the current working copy. Adjust the example values for your PDF before running. Read-only examples and functions that return a count use `print()` to show the result in the preview log.

Use the Function Browser to insert examples or type `doc.` for suggestions. Pages and item numbers start at 1.

## Ask for input

| Example | Result |
| --- | --- |
| `ask_text("Author")` | Non-empty text |
| `ask_date("Review date")` | Valid calendar date as YYYY-MM-DD text |
| `ask_pages("Pages to rotate")` | Page range text validated against the working copy |
| `ask_number("Starting number")` | Signed whole number |

These functions are available without the `doc.` prefix. See [how prompts work in batches](automations.md#ask-for-values-when-running).

## Inspect

| Example | Effect |
| --- | --- |
| `print(doc.page_count());` | Number of pages in the working copy, including your edits. |
| `print(doc.file_size());` | Current size in bytes before password protection. |
| `print(doc.page_width(1));` | Displayed width in whole PDF points after cropping and rotation. |
| `print(doc.page_height(1));` | Displayed height in whole PDF points. |
| `print(doc.page_label(1));` | Read the navigation label of a page. |
| `print(doc.has_text());` | Does any page contain searchable text? |
| `print(doc.has_forms());` | Check whether the document has form fields. |
| `print(doc.has_image());` | Has an image been selected in Resources? |
| `print(doc.has_reference());` | Has a reference PDF been selected in Resources? |

## Pages

| Example | Effect |
| --- | --- |
| `doc.extract_pages("1");` | Keep only these pages in the requested order. Drops document-level trees such as bookmarks. |
| `doc.delete_pages("2");` | Remove a range such as 2,4-6. At least one page must remain. |
| `doc.reorder_pages("2,1");` | Use every page once, in the order given. Commas and ascending ranges are accepted. |
| `doc.reverse_pages();` | Reverse the entire page sequence. |
| `doc.move_page(2, 1);` | Move a page to its new one-based position. |
| `doc.insert_blank(1);` | Insert an A4 sheet before this page. Page count plus one appends. |
| `doc.append_blank();` | Add an A4 sheet at the end. |
| `doc.insert_pdf(1);` | Insert the PDF selected in Resources before a page. |
| `doc.append_pdf();` | Append all pages of the reference PDF from Resources. |
| `doc.rotate("1", true);` | Turn selected pages by 90°. Use false for left or an empty range for all pages. |
| `doc.crop_pages("1", 18);` | Hide this many points on all four sides. Cropping does not redact. |
| `doc.reset_crop("1");` | Restore full sheets. An empty range means all pages. |
| `doc.resize_pages("1", 595, 842);` | Set sheet dimensions in points. Content stays at its original scale. |
| `doc.pages_per_sheet(2, 2);` | Arrange pages on landscape A4 sheets. Flattens annotation and form appearances. |

## Text & OCR

| Example | Effect |
| --- | --- |
| `print(doc.contains("CONFIDENTIAL"));` | Case-sensitive search in the current copy. OCR scans first. |
| `print(doc.page_text(1));` | Read up to 8 KB of searchable text from a page. Larger results raise an error. |
| `print(doc.count_text("Report"));` | Count non-overlapping, case-sensitive occurrences in extracted page text. |
| `print(doc.find_page("Report"));` | First page with this exact text, or zero if absent. |
| `doc.add_text(1, "Approved", 48, 72, 230, 36, 14);` | Add black, selectable page text in a box. All measurements are in points. |
| `print(doc.replace_text("Draft", "Final"));` | Replace exact matches inside editable text runs. Returns the count. No reflow or redaction. |
| `doc.ocr();` | Run local OCR where a page has fewer than 20 non-space characters. |
| `doc.ocr_pages("1");` | Run local OCR on the selected pages that need it. |

## Forms

| Example | Effect |
| --- | --- |
| `print(doc.field_count());` | Number of interactive fields. |
| `print(doc.field_name(1));` | Read a field name by one-based position. |
| `print(doc.has_field("Name"));` | Check for a field by exact name. |
| `print(doc.field_value("Name"));` | Read a named field value. |
| `doc.fill_field("Name", "Alex Morgan");` | Fill one named field and regenerate its appearance. |
| `doc.clear_form();` | Clear editable fields while retaining the form. |
| `doc.flatten_form();` | Turn form appearances into static page content. |

## Review

| Example | Effect |
| --- | --- |
| `doc.add_note(1, 36, 72, "Please review");` | Place an editable note at a point on the page. |
| `doc.add_textbox(1, 48, 96, 220, 60, "Review");` | Add an editable text annotation. |
| `doc.add_rectangle(1, 48, 72, 180, 48);` | Outline an area with an editable rectangle. |
| `doc.add_ellipse(1, 48, 72, 180, 48);` | Draw an editable ellipse. |
| `print(doc.highlight_text("Review"));` | Highlight case-sensitive search hits. Returns the number of matches. |
| `print(doc.comment_count());` | Count Ashina-managed review annotations, excluding document layers. |
| `print(doc.comment_text(1));` | Read a managed note or text box by review position. |
| `doc.reply_to_comment(1, "Reviewer", "Checked");` | Add a reply to a managed review thread. |
| `doc.resolve_comment(1, true);` | Resolve or reopen a managed review annotation. |
| `doc.delete_comment(1);` | Delete a managed review annotation and its replies. |
| `doc.remove_comments();` | Remove review annotations, including foreign comments and stamps. Retains fields and links. |

## Privacy

| Example | Effect |
| --- | --- |
| `doc.redact_area(1, 48, 72, 160, 30);` | Burn a black rectangle into a rasterized copy of this page. Inspect the result before sharing. |
| `print(doc.redact_text("CONFIDENTIAL"));` | Burn in case-sensitive search hits. Affected pages become images. Review scans and hidden data separately. |
| `doc.remove_metadata();` | Clear document metadata. Comments and attachments remain. |
| `doc.remove_attachments();` | Remove embedded attachments using sharing cleanup. |
| `doc.sanitize();` | Strip metadata, annotations and attachments and rebuild visible pages as images. Text and forms become static. |
| `doc.flatten_document();` | Render every page as a static image at 150 dpi. |
| `doc.protect();` | Encrypt the final PDF with the password in Resources. No password is stored in code. Cannot export PNGs in this run. |

## Images

| Example | Effect |
| --- | --- |
| `print(doc.image_count(1));` | Count directly editable images on the page. |
| `doc.add_image(1, 48, 72, 160, 80);` | Place the image from Resources in a box on the page. |
| `doc.replace_image(1, 1);` | Replace a directly editable image with the one selected in Resources. |
| `doc.delete_image(1, 1);` | Remove an image by its one-based position on the page. |
| `doc.extract_image(1, 1);` | Queue a directly editable image as a PNG for export after preview. |
| `doc.capture_area(1, 48, 72, 240, 120);` | Capture a page region at 144 dpi as a PNG for export. |

## Navigation

| Example | Effect |
| --- | --- |
| `print(doc.bookmark_count());` | Count entries at all outline levels. |
| `print(doc.bookmark_title(1));` | Read the title of a bookmark in outline order. |
| `doc.add_bookmark("Introduction", 1);` | Append a top-level bookmark. |
| `doc.rename_bookmark(1, "Overview");` | Rename a bookmark without changing its destination. |
| `doc.remove_bookmarks();` | Remove the document outline. |
| `print(doc.link_count());` | Count recognized page and web links. |
| `doc.add_link(1, 48, 72, 120, 24, "https://example.org");` | Add a clickable web or mail link over an existing area. No web requests run. |
| `doc.add_page_link(1, 48, 108, 120, 24, 1);` | Add a clickable area leading to a page in this PDF. |
| `doc.remove_links();` | Remove link annotations while preserving other annotations. |

## Headers & marks

| Example | Effect |
| --- | --- |
| `doc.add_header("Report · {page} / {pages}");` | Center a header on each page. Supports {page} and {pages}. |
| `doc.add_footer("Internal · {page}");` | Center a footer on each page. Supports {page} and {pages}. |
| `doc.add_page_numbers();` | Number all pages at bottom center. |
| `doc.add_bates("AUD-", 1, 6);` | Add padded sequential Bates identifiers at bottom right. |
| `doc.remove_headers_footers();` | Remove Ashina headers and footers, including page and Bates numbers. |
| `doc.watermark("DRAFT", 20);` | Stamp all pages at 5–100% opacity. Omit percent for 25%. |
| `doc.remove_watermarks();` | Remove watermarks added by Ashina. |

## Properties

| Example | Effect |
| --- | --- |
| `print(doc.title());` | Read the document title. |
| `print(doc.author());` | Read the document author. |
| `print(doc.subject());` | Read the document subject. |
| `print(doc.keywords());` | Read document keywords. |
| `doc.set_title("Report");` | Set or clear the document title. |
| `doc.set_author("Team");` | Set or clear the author. |
| `doc.set_subject("Review");` | Set or clear the subject. |
| `doc.set_keywords("PDF, review");` | Set or clear keywords. |
| `doc.compress("balanced");` | Keep the smaller result. Use high, balanced, small, smaller or minimum. |

## Compare

| Example | Effect |
| --- | --- |
| `print(doc.compare_text());` | Compare words against the reference PDF. Returns changed groups and logs a summary. OCR scans first. |
| `print(doc.compare_visual());` | Compare rendered pages with the reference PDF. Returns changed regions and logs affected pages. |
